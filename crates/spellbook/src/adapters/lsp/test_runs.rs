//! Tests in the editor: `spellbook.test` runs the tests for a place (or a file, every test, the
//! last run, its failures) on a thread of its own, only in a project trusted with its `[test]`
//! commands; `spellbook.testStop` stops it; `spellbook.testResults` draws the last run again;
//! `spellbook.testsFor` answers where the tests (or, from a test, the code) are, and jumps
//! there when there is one place.
//!
//! What the person sees, all drawn by core's `results_view`:
//!
//! - `sorcerer/testRun`, to an editor that said it handles it: `{ run, started, lines }` (draw
//!   these lines), `{ run, append }` (add these), `{ run, ended, lines }` (draw these). A line is
//!   `{ text, spans: [{ start, end, role }], target?: { uri, line }, fold? }`, columns in UTF-16
//!   code units and lines from 0, as the protocol counts them;
//! - a progress line (`testing… 3 done`), for every editor;
//! - each failure as an error diagnostic on its test, merged into the file's own diagnostics
//!   (source `spellbook test`); it goes when a run covers the test again, or when the test's
//!   text changes on save;
//! - to an editor that does not draw the results, a message when the run ends.
//!
//! One run at a time in a project: a new run stops the one going, and so does `shutdown`.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

use lsp_server::ResponseError;
use lsp_types::{
    Diagnostic, DiagnosticRelatedInformation, DiagnosticSeverity, Location, MessageType, Position,
    Range,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sorcerer_core::adapters::process_test_runner::ProcessTestRunner;
use sorcerer_core::adapters::project_tests::{PlannedRun, ProjectTests, RunEvent, TestsAsked};
use sorcerer_core::domain::fingerprint::{Fingerprint, fingerprint};
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::domain::project_tests::results_view::{
    ViewFor, ViewLine, output_line, results_view, running_view,
};
use sorcerer_core::domain::project_tests::test_run::{
    RunEnded, RunRequest, TestPlace, TestResult, TestRun, TestStatus,
};
use sorcerer_core::domain::project_tests::tests_for_place::{Jump, JumpPlace};
use sorcerer_core::ports::test_runner::StopFlag;
use sorcerer_lsp::{Reply, path_of, uri_of};

use super::commands::{invalid, stop};
use super::project_paths::project_relative;
use super::{NOT_TRUSTED, Server, lock};
use crate::adapters::sequence_dir::checks_trusted;
use crate::adapters::wiring::Wired;
use crate::domain::step_status::Trusted;

/// The notification that draws the results in an editor's own buffer.
pub(super) const TEST_RUN_NOTIFICATION: &str = "sorcerer/testRun";

/// The source of a failure's diagnostic.
const SOURCE: &str = "spellbook test";

/// The run going now and the failures shown, shared by the commands and the run's thread.
#[derive(Default)]
pub(super) struct TestRuns {
    next: AtomicU64,
    going: std::sync::Mutex<Option<RunGoing>>,
    /// Each failure's diagnostic, by the path the editor names its file with.
    failures: std::sync::Mutex<HashMap<PathBuf, Vec<FailureMark>>>,
}

/// The run going: its number, the flag that stops it, and what ends when its programs are
/// gone (the run's thread drops the other end once the runner has stopped its whole group).
struct RunGoing {
    id: u64,
    flag: StopFlag,
    gone: mpsc::Receiver<()>,
}

/// A failure's diagnostic, and what tells when it no longer holds: the test's name and its
/// text's fingerprint when the run ended.
#[derive(Debug, Clone)]
pub(super) struct FailureMark {
    diagnostic: Diagnostic,
    test: String,
    fingerprint: Option<Fingerprint>,
}

impl TestRuns {
    /// Stops the run going, if one is; answers whether one was. Does not wait.
    pub(super) fn stop(&self) -> bool {
        self.stopped().is_some()
    }

    /// Stops the run going and waits until its programs are gone: the server is about to
    /// exit, and nothing else would stop them. (Waiting is bounded: the runner kills the whole
    /// group as soon as it sees the flag, then reads what is left of its output.)
    pub(super) fn stop_and_wait(&self) {
        if let Some(gone) = self.stopped() {
            let _ = gone.recv();
        }
    }

    /// Raises the flag of the run going and forgets it; its `gone` end, when there was one.
    fn stopped(&self) -> Option<mpsc::Receiver<()>> {
        let going = lock(&self.going).take()?;
        going.flag.raise();
        Some(going.gone)
    }

    /// Makes a new run the one going, stopping the one before: its number, its flag, and the
    /// end its thread drops once its programs are gone.
    fn start(&self) -> (u64, StopFlag, mpsc::Sender<()>) {
        self.stop();
        let id = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        let flag = StopFlag::default();
        let (sender, gone) = mpsc::channel();
        *lock(&self.going) = Some(RunGoing {
            id,
            flag: flag.clone(),
            gone,
        });
        (id, flag, sender)
    }

    /// Forgets the run if it is still the one going.
    fn ended(&self, id: u64) {
        let mut going = lock(&self.going);
        if going.as_ref().is_some_and(|run| run.id == id) {
            *going = None;
        }
    }

    /// The failures' diagnostics in a file, by the path the editor names it with.
    pub(super) fn diagnostics_in(&self, path: &Path) -> Vec<Diagnostic> {
        lock(&self.failures)
            .get(path)
            .map(|marks| marks.iter().map(|mark| mark.diagnostic.clone()).collect())
            .unwrap_or_default()
    }

    /// Whether any failure is shown in the file.
    fn has_failures_in(&self, path: &Path) -> bool {
        lock(&self.failures)
            .get(path)
            .is_some_and(|marks| !marks.is_empty())
    }
}

/// `spellbook.test`'s argument.
#[derive(Debug, Deserialize)]
struct TestAsked {
    uri: Option<String>,
    position: Option<Position>,
    scope: Scope,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Scope {
    Here,
    File,
    All,
    Last,
    Failed,
}

/// `spellbook.testsFor`'s argument. `editorPicks`: the editor shows a list itself when there
/// are several places, and opens a file not there yet as a new buffer.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TestsForAsked {
    uri: String,
    position: Option<Position>,
    #[serde(default)]
    editor_picks: bool,
}

impl Server {
    /// `[{ uri, position?, scope }]`: plans the run and answers `{ run, title }` at once, then
    /// runs it on a thread; or answers `{ stop }` with the sentence that says why nothing runs.
    pub(super) fn test(self: &Arc<Self>, wired: &Wired, arguments: &[Value], reply: Reply) {
        let asked: TestAsked = match one_argument(arguments) {
            Ok(asked) => asked,
            Err(e) => return reply.send(Err(e)),
        };
        if checks_trusted(self.cfg.trust.as_ref(), &wired.project) == Trusted::No {
            return reply.send(Ok(stop(NOT_TRUSTED)));
        }
        let tests = ProjectTests::new(wired.project.clone(), wired.view.cache().clone());
        let planned = self
            .tests_asked(wired, &asked)
            .and_then(|asked| tests.plan_asked(&asked));
        let planned = match planned {
            Ok(planned) => self.with_unsaved(wired, planned),
            Err(sentence) => return reply.send(Ok(stop(&sentence))),
        };
        let (id, flag, gone) = self.test_runs.start();
        reply.send(Ok(json!({ "run": id, "title": planned.title })));
        let server = Arc::clone(self);
        std::thread::spawn(move || server.run_tests(&tests, &planned, id, &flag, gone));
    }

    /// What the argument asks, with its file from the project's root.
    fn tests_asked(&self, wired: &Wired, asked: &TestAsked) -> Result<TestsAsked, String> {
        let file = match &asked.uri {
            Some(uri) => Some(editor_file(wired, uri)?),
            None => None,
        };
        let need_file = || file.clone().ok_or_else(|| NO_FILE.to_string());
        Ok(match asked.scope {
            Scope::Here => match asked.position {
                Some(position) => TestsAsked::Here {
                    file: need_file()?,
                    line: position.line + 1,
                },
                None => TestsAsked::File { file: need_file()? },
            },
            Scope::File => TestsAsked::File { file: need_file()? },
            Scope::All => TestsAsked::All { file },
            Scope::Last => TestsAsked::Last,
            Scope::Failed => TestsAsked::Failed,
        })
    }

    /// The run, with the files it covers whose editor text differs from the disk: those changes
    /// are not run.
    fn with_unsaved(&self, wired: &Wired, planned: PlannedRun) -> PlannedRun {
        let unsaved = planned
            .covered
            .iter()
            .filter(|file| {
                let path = self.root.join(file);
                let on_disk = std::fs::read_to_string(wired.project.root.join(file)).ok();
                self.client
                    .text_of(&path)
                    .is_some_and(|(_, text)| Some(text) != on_disk)
            })
            .cloned()
            .collect();
        PlannedRun { unsaved, ..planned }
    }

    /// Story: draw the run starting; run it, appending each line and counting the results on
    /// the progress line; show its failures as diagnostics; draw the results (or, for an
    /// editor that draws none, say how it went).
    fn run_tests(
        &self,
        tests: &ProjectTests,
        planned: &PlannedRun,
        id: u64,
        flag: &StopFlag,
        gone: mpsc::Sender<()>,
    ) {
        let project_file = |path: &str| tests.project_file(&planned.dir, path);
        let draws = self.client.handles(TEST_RUN_NOTIFICATION);
        self.notify_run(
            id,
            "started",
            &planned.title,
            running_view(&planned.title, &[], &project_file),
        );
        let progress = self.client.work_done("spellbook", &testing_text(0));
        let mut heard = 0;
        let run = tests.run(
            planned,
            &ProcessTestRunner,
            flag,
            &mut |event| match event {
                RunEvent::Line(line) if draws => {
                    let lines = [output_line(line, "  ", &project_file)];
                    self.client.notify_sorcerer(
                        TEST_RUN_NOTIFICATION,
                        json!({ "run": id, "append": self.view_json(&lines) }),
                    );
                }
                RunEvent::Line(_) => {}
                RunEvent::Result(_) => {
                    heard += 1;
                    progress.report(&testing_text(heard));
                }
            },
        );
        drop(gone);
        self.test_runs.ended(id);
        self.show_failures(tests, &run);
        let view = results_view(&run, ViewFor::Editor, &project_file);
        self.notify_run(id, "ended", &planned.title, view);
        progress.end(Some(&summary_text(&run)));
        if !draws {
            self.client
                .say(message_kind(&run.ended), &summary_text(&run));
        }
    }

    /// `{ run, <what>: title, lines }`, to an editor that draws the results.
    fn notify_run(&self, id: u64, what: &str, title: &str, lines: Vec<ViewLine>) {
        self.client.notify_sorcerer(
            TEST_RUN_NOTIFICATION,
            json!({ "run": id, what: title, "lines": self.view_json(&lines) }),
        );
    }

    /// The lines as the editor reads them: each target a `{ uri, line }` with the line from 0.
    fn view_json(&self, lines: &[ViewLine]) -> Value {
        Value::Array(
            lines
                .iter()
                .map(|line| {
                    let mut drawn = json!({ "text": line.text, "spans": line.spans });
                    if let Some(target) = &line.target {
                        drawn["target"] = self.place_json(&target.file, target.line, None);
                    }
                    if let Some(fold) = line.fold {
                        drawn["fold"] = json!(fold);
                    }
                    drawn
                })
                .collect(),
        )
    }

    /// `{ uri, line, label? }`, the line from 0.
    fn place_json(&self, file: &str, line: u32, label: Option<&str>) -> Value {
        let mut place = json!({
            "uri": uri_of(&self.root.join(file)).as_str(),
            "line": line.saturating_sub(1),
        });
        if let Some(label) = label {
            place["label"] = json!(label);
        }
        place
    }

    /// The run's failures as diagnostics: every file the run covered loses the ones it had,
    /// and gets the new ones; each such file is published again.
    fn show_failures(&self, tests: &ProjectTests, run: &TestRun) {
        if !matches!(run.ended, RunEnded::Passed | RunEnded::Failed) {
            return;
        }
        let marks = failure_marks(tests, run, &self.root);
        let covered: BTreeSet<PathBuf> = run
            .expected
            .iter()
            .map(|test| self.root.join(&test.file))
            .chain(marks.keys().cloned())
            .collect();
        let cleared: BTreeSet<PathBuf> = {
            let mut failures = lock(&self.test_runs.failures);
            // A run of every test covers every test of its language shown, whatever file holds
            // it (another language's tests are not its run_all's).
            let cleared: BTreeSet<PathBuf> = match run.request {
                RunRequest::All { .. } => failures
                    .keys()
                    .filter(|path| self.is_of_language(tests, path, &run.language))
                    .cloned()
                    .collect(),
                _ => covered.clone(),
            };
            for path in &cleared {
                failures.remove(path);
            }
            failures.extend(marks);
            cleared
        };
        for path in cleared.union(&covered) {
            self.republish(path);
        }
    }

    /// Whether the file the editor names belongs to the language.
    fn is_of_language(&self, tests: &ProjectTests, path: &Path, language: &str) -> bool {
        project_relative(&tests.project, path)
            .and_then(|file| tests.project.languages.for_path(&file))
            .is_some_and(|found| found.name == language)
    }

    /// After a save: the failures of tests whose text changed (or that are gone) no longer
    /// hold, so they go.
    pub(super) fn forget_changed_failures(&self, path: &Path) {
        if !self.test_runs.has_failures_in(path) {
            return;
        }
        let Ok(wired) = self.wired_for_commands() else {
            return;
        };
        let Some(file) = project_relative(&wired.project, path) else {
            return;
        };
        let tests = ProjectTests::new(wired.project.clone(), wired.view.cache().clone());
        let now = fingerprints_of_tests(&tests, &file);
        if let Some(marks) = lock(&self.test_runs.failures).get_mut(path) {
            marks.retain(|mark| {
                mark.fingerprint.is_some() && now.get(&mark.test) == mark.fingerprint.as_ref()
            });
        }
    }

    /// `[]`: stops the run going; `{ stop }` when none is.
    pub(super) fn test_stop(&self) -> Value {
        match self.test_runs.stop() {
            true => json!({}),
            false => stop(NO_RUN_GOING),
        }
    }

    /// `[]`: the last run drawn again, `{ title, lines }`, or `{ stop }` when there is none.
    pub(super) fn test_results(&self, wired: &Wired) -> Value {
        let tests = ProjectTests::new(wired.project.clone(), wired.view.cache().clone());
        let Some(run) = tests.last_run() else {
            return stop(NO_LAST_RUN);
        };
        let dir = wired.project.root.join(&run.dir);
        let project_file = |path: &str| tests.project_file(&dir, path);
        let lines = results_view(&run, ViewFor::Editor, &project_file);
        json!({ "title": run.title, "lines": self.view_json(&lines) })
    }

    /// `[{ uri, position?, editorPicks? }]`: where the tests (or the code) are, `{ places:
    /// [{ uri, line, label }], missing? }`. One place is also opened in the editor; several
    /// open the first unless the editor picks; a file not there yet is said unless the editor
    /// opens it.
    pub(super) fn tests_for(
        &self,
        wired: &Wired,
        arguments: &[Value],
    ) -> Result<Value, ResponseError> {
        let asked: TestsForAsked = one_argument(arguments)?;
        let file = match editor_file(wired, &asked.uri) {
            Ok(file) => file,
            Err(sentence) => return Ok(stop(&sentence)),
        };
        let tests = ProjectTests::new(wired.project.clone(), wired.view.cache().clone());
        let line = asked.position.map(|position| position.line + 1);
        let jump = match tests.jump(&file, line) {
            Ok(jump) => jump,
            Err(sentence) => return Ok(stop(&sentence)),
        };
        self.show_jump(&jump, asked.editor_picks);
        Ok(self.jump_json(&jump))
    }

    fn show_jump(&self, jump: &Jump, editor_picks: bool) {
        match jump {
            Jump::Places(places) if places.len() == 1 || !editor_picks => {
                if let Some(first) = places.first() {
                    let at = Position::new(first.line.saturating_sub(1), 0);
                    self.client
                        .show_document(&self.root.join(&first.path), Some(Range::new(at, at)));
                }
            }
            Jump::Places(_) => {}
            Jump::Missing { path } if !editor_picks => {
                self.client
                    .say(MessageType::INFO, &not_there_yet_text(path));
            }
            Jump::Missing { .. } => {}
        }
    }

    fn jump_json(&self, jump: &Jump) -> Value {
        match jump {
            Jump::Places(places) => json!({
                "places": places
                    .iter()
                    .map(|place: &JumpPlace| self.place_json(&forward_slashes(&place.path), place.line, Some(&place.label)))
                    .collect::<Vec<_>>()
            }),
            Jump::Missing { path } => json!({
                "places": [],
                "missing": uri_of(&self.root.join(path)).as_str(),
            }),
        }
    }
}

/// The one object argument of a command.
fn one_argument<T: serde::de::DeserializeOwned>(arguments: &[Value]) -> Result<T, ResponseError> {
    let first = arguments
        .first()
        .cloned()
        .ok_or_else(|| invalid("the command takes one object argument"))?;
    serde_json::from_value(first).map_err(invalid)
}

/// The editor's file, from the project's root.
fn editor_file(wired: &Wired, uri: &str) -> Result<PathBuf, String> {
    let uri: lsp_types::Uri = uri.parse().map_err(|_| format!("not a file: {uri}"))?;
    let path = path_of(&uri).ok_or_else(|| format!("not a file: {}", uri.as_str()))?;
    project_relative(&wired.project, &path).ok_or_else(|| outside_text(&path))
}

/// Each failure as a diagnostic on its test (in the test file), with its failure's place as
/// related information when that is elsewhere; by the path the editor names each file with.
fn failure_marks(
    tests: &ProjectTests,
    run: &TestRun,
    root: &Path,
) -> HashMap<PathBuf, Vec<FailureMark>> {
    let texts: HashMap<String, String> = run
        .expected
        .iter()
        .filter_map(|test| {
            let text = std::fs::read_to_string(tests.project.root.join(&test.file)).ok()?;
            Some((test.file.clone(), text))
        })
        .collect();
    run.failed()
        .filter_map(|failed| FailureMark::of(failed, run, &texts, root))
        .fold(HashMap::new(), |mut marks, (path, mark)| {
            marks.entry(path).or_insert_with(Vec::new).push(mark);
            marks
        })
}

impl FailureMark {
    /// A failure's mark and the path of the file it goes in: on its test (the expected test
    /// whose id is the reported name), with where it failed as related information when that
    /// is elsewhere; on where it failed when no test is known; nowhere when neither is.
    fn of(
        failed: &TestResult,
        run: &TestRun,
        texts: &HashMap<String, String>,
        root: &Path,
    ) -> Option<(PathBuf, FailureMark)> {
        let expected = run.expected.iter().find(|test| test.id == failed.name);
        let declared = expected.map(|test| TestPlace {
            file: test.file.clone(),
            line: test.case.span.start,
        });
        let at = declared.clone().or_else(|| failed.place.clone())?;
        let related = failed
            .place
            .clone()
            .filter(|place| Some(place) != declared.as_ref());
        let fingerprint = expected.and_then(|test| {
            let text = texts.get(&test.file)?;
            Some(fingerprint(text, test.case.span))
        });
        let mark = FailureMark {
            diagnostic: failure_diagnostic(
                &at,
                related.as_ref(),
                &failed.label,
                &failed.message,
                root,
            ),
            test: expected.map_or(failed.name.clone(), |test| test.case.name.clone()),
            fingerprint,
        };
        Some((root.join(&at.file), mark))
    }
}

fn failure_diagnostic(
    at: &TestPlace,
    related: Option<&TestPlace>,
    name: &str,
    message: &[String],
    root: &Path,
) -> Diagnostic {
    let line = at.line.saturating_sub(1);
    let range = |line: u32| Range::new(Position::new(line, 0), Position::new(line + 1, 0));
    Diagnostic {
        range: range(line),
        severity: Some(DiagnosticSeverity::ERROR),
        source: Some(SOURCE.into()),
        message: failure_text(name, message),
        related_information: related.map(|place| {
            vec![DiagnosticRelatedInformation {
                location: Location::new(
                    uri_of(&root.join(&place.file)),
                    range(place.line.saturating_sub(1)),
                ),
                message: FAILED_HERE.into(),
            }]
        }),
        ..Diagnostic::default()
    }
}

/// Each test's text fingerprint in the file now, by its name.
fn fingerprints_of_tests(tests: &ProjectTests, file: &Path) -> HashMap<String, Fingerprint> {
    let Ok(pair) = tests.pair_of(file) else {
        return HashMap::new();
    };
    let Ok(text) = std::fs::read_to_string(tests.project.root.join(file)) else {
        return HashMap::new();
    };
    pair.cases
        .unwrap_or_default()
        .into_iter()
        .map(|case| (case.name.clone(), fingerprint(&text, case.span)))
        .collect()
}

fn message_kind(ended: &RunEnded) -> MessageType {
    match ended {
        RunEnded::Passed | RunEnded::NoTestsRan | RunEnded::Stopped => MessageType::INFO,
        RunEnded::Failed | RunEnded::Broken { .. } | RunEnded::TimedOut { .. } => {
            MessageType::ERROR
        }
    }
}

// The runs' text.

const NO_FILE: &str = "spellbook: open a file to run its tests";

const NO_RUN_GOING: &str = "spellbook: no test run is going";

const NO_LAST_RUN: &str = "spellbook: no tests have run in this project yet";

const FAILED_HERE: &str = "failed here";

/// `testing… 3 done`.
fn testing_text(heard: usize) -> String {
    format!("testing… {heard} done")
}

/// `spellbook: workout_test.rs · 2 tests for Workout::add_set: 1 failed · 1 passed`,
/// `…: broken: error[E0425]…`.
fn summary_text(run: &TestRun) -> String {
    let how = match &run.ended {
        RunEnded::Broken { why } => format!("broken: {why}"),
        RunEnded::Stopped => "stopped".into(),
        RunEnded::TimedOut { seconds } => format!("stopped after {seconds} s"),
        RunEnded::NoTestsRan => "no tests ran".into(),
        RunEnded::Passed | RunEnded::Failed => {
            let failed = run.count(TestStatus::Failed);
            let passed = run.count(TestStatus::Passed);
            match failed {
                0 => format!("{passed} passed"),
                _ => format!("{failed} failed · {passed} passed"),
            }
        }
    };
    format!("spellbook: {}: {how}", run.title)
}

/// `add_set_appends failed: assertion failed: weight > 0`, the message's lines after it.
fn failure_text(name: &str, message: &[String]) -> String {
    match message {
        [] => format!("{name} failed"),
        lines => format!("{name} failed: {}", lines.join("\n")),
    }
}

/// `spellbook: src/a/b_test.rs is not there yet`.
fn not_there_yet_text(path: &Path) -> String {
    format!("spellbook: {} is not there yet", forward_slashes(path))
}

fn outside_text(path: &Path) -> String {
    format!("spellbook: {} is not in this project", path.display())
}
