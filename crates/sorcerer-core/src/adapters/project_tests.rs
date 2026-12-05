//! A project's tests from the disk: a file and its pair read (`domain/project_tests` chooses),
//! a run planned and run through a [`TestRunner`], and the last run kept in
//! `.sorcerer/state/tests/last.json`. Every tool that runs tests (spellbook now; lackey,
//! conjure and scry later) goes through here, so none needs another installed.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::adapters::files_view::FilesView;
use crate::adapters::grammar::GrammarCache;
use crate::adapters::json_store::Store;
use crate::domain::imports_table::imports_table;
use crate::domain::language::Language;
use crate::domain::paths::forward_slashes;
use crate::domain::project::Project;
use crate::domain::project_tests::junit_report::{ReportedCase, reported_cases};
use crate::domain::project_tests::output_lines::OutputLines;
use crate::domain::project_tests::paired_file::{code_path_of, tests_path_in};
use crate::domain::project_tests::test_cases::{TestCase, has_tests_query, test_cases_of};
use crate::domain::project_tests::test_command::ExpectedTest;
use crate::domain::project_tests::test_command::{
    CommandTables, RunScope, TestCommand, command_stop_text, test_command,
};
use crate::domain::project_tests::test_run::RunRequest;
use crate::domain::project_tests::test_run::{
    FailurePatterns, HeardResult, LAST_RUN_STORE, LastRun, ProcessEnded, RunEnded, RunTally,
    TestRun,
};
use crate::domain::project_tests::test_table::{OutputFormat, TestTable, test_table};
use crate::domain::project_tests::tests_for_place::{
    Asked, Jump, PairRead, Role, TestsChosen, file_name, jump_places, no_tests_text,
    tests_for_place, why_chosen_text,
};
use crate::domain::versioned::Snapshot;
use crate::ports::test_runner::{StopFlag, TestRunner};
use crate::ports::view::CodebaseView;

/// The project and the grammars its files are read with.
#[derive(Clone)]
pub struct ProjectTests {
    pub project: Arc<Project>,
    pub cache: GrammarCache,
}

impl ProjectTests {
    pub fn new(project: Arc<Project>, cache: GrammarCache) -> ProjectTests {
        ProjectTests { project, cache }
    }

    /// The file (from the project's root) and its pair, with the test file's tests and the
    /// code file's units read from the disk. An error is the sentence that says why the file
    /// has no pair: no language covers it, its language sets no `[test] tests_for`, or its
    /// folder is outside `dir_replace`.
    ///
    /// Example: with `tests_for = "{= dir =}/{= stem =}_test.ext"`, `src/a/b.ext` is a code
    /// file whose tests are `src/a/b_test.ext`, and `src/a/b_test.ext` a test file for
    /// `src/a/b.ext`.
    pub fn pair_of(&self, file: &Path) -> Result<PairRead, String> {
        let language = self.language_of(file)?;
        let table = test_table(language).map_err(|e| e.to_string())?;
        let role = role_of(&table, language, file)?;
        let view = FilesView::new(Arc::clone(&self.project), self.cache.clone());
        let pair = PairRead {
            asked: file.to_path_buf(),
            role,
            tests_exist: false,
            code_exists: false,
            cases: None,
            units: Vec::new(),
            language: language.name.clone(),
            unit_separator: language.unit_separator.clone(),
        };
        self.on_disk_inside(pair.tests_file())?;
        self.on_disk_inside(pair.code_file())?;
        let tests_exist = view.exists(pair.tests_file());
        let code_exists = view.exists(pair.code_file());
        let cases = match tests_exist {
            true => self.cases_in(language, pair.tests_file())?,
            false => has_tests_query(language).then(Vec::new),
        };
        let units = match code_exists {
            true => view.units(pair.code_file()).map_err(|e| e.to_string())?,
            false => Vec::new(),
        };
        Ok(PairRead {
            tests_exist,
            code_exists,
            cases,
            units,
            ..pair
        })
    }

    /// The scope with its files named by their real place in the project (links inside the
    /// project followed), as the run's folder is: a test file named through a link would not
    /// lie under the folder the run starts in, and its module slots would not be read from it.
    fn through_no_links(&self, scope: RunScope) -> RunScope {
        let RunScope::Chosen(chosen) = scope else {
            return scope;
        };
        RunScope::Chosen(TestsChosen {
            tests_file: self.real_place(&chosen.tests_file),
            code_file: self.real_place(&chosen.code_file),
            ..chosen
        })
    }

    /// The file's path from the project's root with links followed; as given when it is not on
    /// disk or not inside.
    fn real_place(&self, file: &Path) -> PathBuf {
        let real = || {
            let root = dunce::canonicalize(&self.project.root).ok()?;
            let found = dunce::canonicalize(self.project.root.join(file)).ok()?;
            Some(PathBuf::from(forward_slashes(
                found.strip_prefix(&root).ok()?,
            )))
        };
        real().unwrap_or_else(|| file.to_path_buf())
    }

    /// A pair file that is on disk must be inside the project with links followed: a folder
    /// on its way may be a link a commit put there, and the file would be read (and shown)
    /// from elsewhere.
    fn on_disk_inside(&self, file: &Path) -> Result<(), String> {
        let Ok(found) = dunce::canonicalize(self.project.root.join(file)) else {
            return Ok(());
        };
        let root = dunce::canonicalize(&self.project.root).map_err(|e| e.to_string())?;
        match found.starts_with(&root) {
            true => Ok(()),
            false => Err(outside_the_project_text(&forward_slashes(file))),
        }
    }

    /// What the file is to its pair, from the tables alone (nothing is parsed): cheap enough for
    /// an editor asking on every cursor move.
    pub fn role_of(&self, file: &Path) -> Result<Role, String> {
        let language = self.language_of(file)?;
        let table = test_table(language).map_err(|e| e.to_string())?;
        role_of(&table, language, file)
    }

    /// The language a file belongs to, or the sentence that says none does.
    pub fn language_of(&self, file: &Path) -> Result<&Language, String> {
        self.project
            .languages
            .for_path(file)
            .ok_or_else(|| no_language_text(file))
    }

    /// The tests a file holds; `None` when its language has no `tests.scm`.
    fn cases_in(&self, language: &Language, file: &Path) -> Result<Option<Vec<TestCase>>, String> {
        if !has_tests_query(language) {
            return Ok(None);
        }
        let loaded = self
            .project
            .languages
            .load(&language.name, &self.cache)
            .map_err(|e| e.to_string())?;
        let text = std::fs::read_to_string(self.project.root.join(file))
            .map_err(|e| format!("{}: {e}", forward_slashes(file)))?;
        test_cases_of(&loaded, &text)
            .map(Some)
            .map_err(|e| e.to_string())
    }

    /// The run for a scope, ready to start: its command, the folder it runs in, and how its
    /// output is read. `language` is the language whose `[test]` runs it (for `RunScope::All`,
    /// the one asked for); `unsaved` the covered files the editor has unsaved changes in. An
    /// error is the sentence that says which key is missing or wrong.
    pub fn plan(
        &self,
        language: &Language,
        scope: RunScope,
        request: RunRequest,
    ) -> Result<PlannedRun, String> {
        let table = test_table(language).map_err(|e| e.to_string())?;
        let imports = imports_table(language).map_err(|e| e.to_string())?;
        let scope = self.through_no_links(scope);
        let dir = self.run_dir(&table, tests_file_of(&scope));
        let run_dir = self.relative_dir(&dir);
        let tables = CommandTables {
            language,
            test: &table,
            imports: &imports,
            run_dir: &run_dir,
        };
        let cases_of_file = match &scope {
            RunScope::Chosen(chosen) => self
                .cases_in(language, &chosen.tests_file)?
                .unwrap_or_default(),
            RunScope::All | RunScope::Again { .. } => Vec::new(),
        };
        let command = test_command(&tables, &scope, &cases_of_file)
            .map_err(|stop| command_stop_text(&stop))?;
        let reading = Reading::of(&table, &language.name)?;
        Ok(PlannedRun {
            title: title_of(&scope),
            language: language.name.clone(),
            request,
            covered: covered_by(&scope),
            command,
            dir,
            timeout: table.timeout.map(Duration::from_secs),
            reading,
            unsaved: Vec::new(),
        })
    }

    /// The run a person asked for, ready to start (see [`TestsAsked`]). An error is the
    /// sentence that says why nothing runs: no pair, no test file yet, a key missing, no last
    /// run.
    ///
    /// Example: `Here { file: "src/a/b.ext", line: 9 }` with line 9 inside `B::add` and two
    /// tests in `src/a/b_test.ext` calling `add` plans those two.
    pub fn plan_asked(&self, asked: &TestsAsked) -> Result<PlannedRun, String> {
        match asked {
            TestsAsked::Here { file, line } => self.plan_place(file, Asked::Line(*line)),
            TestsAsked::File { file } => self.plan_place(file, Asked::File),
            TestsAsked::All { file } => self.plan_all(file.as_deref()),
            TestsAsked::Last => self.plan_last(),
            TestsAsked::Failed => self.plan_failed(),
        }
    }

    fn plan_place(&self, file: &Path, asked: Asked) -> Result<PlannedRun, String> {
        let pair = self.pair_of(file)?;
        let chosen = tests_for_place(&pair, asked).map_err(|no| no_tests_text(&no))?;
        let language = self.language_of(file)?;
        let file = forward_slashes(file);
        let request = match asked {
            Asked::Line(line) => RunRequest::Here { file, line },
            Asked::File => RunRequest::File { file },
        };
        self.plan(language, RunScope::Chosen(chosen), request)
    }

    fn plan_all(&self, file: Option<&Path>) -> Result<PlannedRun, String> {
        let language = self.language_running_all(file)?;
        let request = RunRequest::All {
            file: file.map(forward_slashes),
        };
        self.plan(language, RunScope::All, request)
    }

    /// The language whose `run_all` runs every test: the file's, or, with no file, the one
    /// language that sets `run_all`.
    fn language_running_all(&self, file: Option<&Path>) -> Result<&Language, String> {
        if let Some(file) = file {
            return self.language_of(file);
        }
        let languages = &self.project.languages;
        let running: Vec<&Language> = languages
            .names()
            .into_iter()
            .filter_map(|name| languages.get(name))
            .filter(|language| test_table(language).is_ok_and(|table| table.run_all.is_some()))
            .collect();
        match running.as_slice() {
            [one] => Ok(one),
            [] => Err(NO_RUN_ALL.to_string()),
            several => Err(several_run_all_text(several)),
        }
    }

    /// The last run asked again of the tables as they are now: what was asked is kept, never
    /// the command, so nothing runs that the current (trusted) `[test]` table does not make.
    fn plan_last(&self) -> Result<PlannedRun, String> {
        let last = self.last_run().ok_or(NO_LAST_RUN)?;
        match &last.request {
            RunRequest::Here { file, line } => {
                self.plan_place(&inside_project(file)?, Asked::Line(*line))
            }
            RunRequest::File { file } => self.plan_place(&inside_project(file)?, Asked::File),
            RunRequest::All { file } => match file {
                Some(file) => self.plan_all(Some(&inside_project(file)?)),
                None => self.plan_all(None),
            },
            RunRequest::Ids { ids } => self.plan_ids(&last, ids.clone()),
        }
    }

    /// The tests that failed in the last run, by the names the runner reported them with.
    fn plan_failed(&self) -> Result<PlannedRun, String> {
        let last = self.last_run().ok_or(NO_LAST_RUN)?;
        let ids: Vec<String> = last.failed().map(|failed| failed.name.clone()).collect();
        if ids.is_empty() {
            return Err(NONE_FAILED.to_string());
        }
        self.plan_ids(&last, ids)
    }

    /// Tests by id through the current `run_tests` (an id that starts with `-` is refused
    /// there). What the last run knew of them places their results, a file outside the
    /// project left out.
    fn plan_ids(&self, last: &TestRun, ids: Vec<String>) -> Result<PlannedRun, String> {
        let expected: Vec<ExpectedTest> = last
            .expected
            .iter()
            .filter(|test| ids.contains(&test.id) && inside_project(&test.file).is_ok())
            .cloned()
            .collect();
        let language = self.named_language(&last.language)?;
        let request = RunRequest::Ids { ids: ids.clone() };
        self.plan(language, RunScope::Again { ids, expected }, request)
    }

    fn named_language(&self, name: &str) -> Result<&Language, String> {
        self.project
            .languages
            .get(name)
            .ok_or_else(|| format!("no language {name}, which ran the last run"))
    }

    /// Where "go to the tests" (or, from a test, "go to the code") goes from a line of the
    /// file, or from the file itself.
    pub fn jump(&self, file: &Path, line: Option<u32>) -> Result<Jump, String> {
        Ok(jump_places(&self.pair_of(file)?, line))
    }

    /// The folder a run starts in: the nearest folder above the test file that holds one of
    /// `[test] root`'s marker files, else the project's root.
    fn run_dir(&self, table: &TestTable, tests_file: Option<&Path>) -> PathBuf {
        let root = &self.project.root;
        let (Some(markers), Some(tests_file)) = (&table.root, tests_file) else {
            return root.clone();
        };
        // Compared on canonical paths: a `..` or a link must not take the run outside.
        let Ok(canonical_root) = dunce::canonicalize(root) else {
            return root.clone();
        };
        root.join(tests_file)
            .ancestors()
            .skip(1)
            .filter_map(|dir| dunce::canonicalize(dir).ok())
            .take_while(|dir| dir.starts_with(&canonical_root))
            .find(|dir| markers.iter().any(|marker| dir.join(marker).exists()))
            .map_or_else(
                || root.clone(),
                |dir| root.join(dir.strip_prefix(&canonical_root).unwrap_or(Path::new(""))),
            )
    }

    /// Runs a planned run through the runner, telling `each` every line and every result as
    /// it is heard, keeps it as the project's last run, and answers it.
    pub fn run(
        &self,
        planned: &PlannedRun,
        runner: &dyn TestRunner,
        stop: &StopFlag,
        each: &mut dyn FnMut(RunEvent),
    ) -> TestRun {
        let started = Instant::now();
        let mut tally = RunTally::new(
            planned.reading.lines.clone(),
            planned.reading.failures.clone(),
        );
        let process = match self.remove_old_report(planned) {
            Err(why) => ProcessEnded::CouldNotStart(why),
            Ok(()) => runner.run(
                &planned.command.args,
                &planned.dir,
                planned.timeout,
                stop,
                &mut |line, stream| {
                    let heard = tally.heard(line, stream);
                    each(RunEvent::Line(line));
                    if let Some(heard) = heard {
                        each(RunEvent::Result(heard));
                    }
                },
            ),
        };
        let report = self.report_of(planned, &process);
        let project_file = |path: &str| self.project_file(&planned.dir, path);
        let (results, output, ended) =
            tally.ended(&process, report, &planned.command.expected, &project_file);
        let run = TestRun {
            title: planned.title.clone(),
            language: planned.language.clone(),
            request: planned.request.clone(),
            command: planned.command.args.clone(),
            dir: self.relative_dir(&planned.dir),
            expected: planned.command.expected.clone(),
            results,
            output,
            ended,
            seconds: started.elapsed().as_secs_f64(),
            unsaved: planned.unsaved.clone(),
            ended_at: chrono::Utc::now().to_rfc3339(),
        };
        self.keep(&run);
        run
    }

    /// Removes the report a run reads, so a report left by an earlier run is never read as
    /// this run's (a runner that stops before writing one leaves none). An error, when the
    /// report's place leaves the project, stops the run before it starts.
    fn remove_old_report(&self, planned: &PlannedRun) -> Result<(), String> {
        if let Some(report) = self.report_path(planned)? {
            let _ = std::fs::remove_file(report);
        }
        Ok(())
    }

    /// The JUnit report's tests, for a run read that way that ran to its end. A report that
    /// is missing, unreadable or no longer inside the project gives no tests, and the run is
    /// judged by its exit.
    fn report_of(&self, planned: &PlannedRun, process: &ProcessEnded) -> Option<Vec<ReportedCase>> {
        if !matches!(process, ProcessEnded::Exited { .. }) {
            return None;
        }
        let report = self.report_path(planned).ok()??;
        let text = std::fs::read_to_string(report).ok()?;
        reported_cases(&text).ok()
    }

    /// Where the report is, checked at the moment it is used: its folder, links followed, must
    /// be inside the project, and the report itself must not be a link. `[test] report` is
    /// checked as text when it is read (relative, no `..`), but a folder on its way can be a
    /// link a commit put there, and removing through it would remove a file elsewhere. A folder
    /// not there yet holds nothing to remove or read. `None`: the run reads no report.
    fn report_path(&self, planned: &PlannedRun) -> Result<Option<PathBuf>, String> {
        let Some(report) = &planned.reading.report else {
            return Ok(None);
        };
        let path = planned.dir.join(report);
        let outside = || report_through_a_link_text(report);
        let root = dunce::canonicalize(&self.project.root).map_err(|e| e.to_string())?;
        if let Some(folder) = path
            .parent()
            .and_then(|folder| dunce::canonicalize(folder).ok())
            && !folder.starts_with(&root)
        {
            return Err(outside());
        }
        if path
            .symlink_metadata()
            .is_ok_and(|meta| meta.file_type().is_symlink())
        {
            return Err(outside());
        }
        Ok(Some(path))
    }

    /// A path the runner printed, as a project file from the root with `/`: tried from the
    /// folder the run started in, then from the root. `None` when no project file is there.
    ///
    /// Example: a run in the crate `crates/app` that prints `src/a.rs:4` names
    /// `crates/app/src/a.ext`.
    pub fn project_file(&self, run_dir: &Path, path: &str) -> Option<String> {
        let root = dunce::canonicalize(&self.project.root).ok()?;
        [run_dir.join(path), self.project.root.join(path)]
            .into_iter()
            .filter_map(|tried| dunce::canonicalize(tried).ok())
            .find(|found| found.is_file() && found.starts_with(&root))
            .and_then(|found| found.strip_prefix(&root).ok().map(forward_slashes))
    }

    fn relative_dir(&self, dir: &Path) -> String {
        dir.strip_prefix(&self.project.root)
            .map(forward_slashes)
            .unwrap_or_else(|_| forward_slashes(dir))
    }

    /// Keeps the run as the project's last. A run stopped (by a new run, or by the person) is
    /// not kept: its thread may end after the run that replaced it. The file is only a cache,
    /// so one that cannot be read (an older version) is replaced; a store that cannot be written
    /// loses only that.
    fn keep(&self, run: &TestRun) {
        if run.ended == RunEnded::Stopped {
            return;
        }
        let Ok(store) = Store::<LastRun>::in_project(&self.project, LAST_RUN_STORE) else {
            return;
        };
        if let Snapshot::Unreadable(_) = store.read().unwrap_or(Snapshot::Absent) {
            let _ = std::fs::remove_file(store.path());
        }
        let _ = store.update(|last| last.run = Some(run.clone()));
    }

    /// The project's last run, when one was kept and can be read.
    pub fn last_run(&self) -> Option<TestRun> {
        let store = Store::<LastRun>::in_project(&self.project, LAST_RUN_STORE).ok()?;
        match store.read().ok()? {
            Snapshot::Current(last) => last.run,
            Snapshot::Absent | Snapshot::Unreadable(_) => None,
        }
    }
}

/// What a file is to its pair: a test file when `tests_for` read backwards names another
/// file, else a code file (its own pair when `tests_for` names the file itself).
/// A pair file must be a plain path inside the project: `tests_for` (or `dir_replace`) is the
/// project's text, and a `..` in it would have the runner read, open or run outside.
fn role_of(table: &TestTable, language: &Language, file: &Path) -> Result<Role, String> {
    if table.tests_for.is_none() {
        return Err(no_tests_for_text(&language.name));
    }
    if let Some(code) = code_path_of(table, language, file).filter(|code| code != file) {
        return Ok(Role::Tests {
            code: inside_project(&forward_slashes(&code))?,
        });
    }
    match tests_path_in(table, language, file).map_err(|e| e.to_string())? {
        Some(tests) if tests == file => Ok(Role::Both),
        Some(tests) => Ok(Role::Code {
            tests: inside_project(&forward_slashes(&tests))?,
        }),
        None => Err(outside_dir_replace_text(file, &language.name)),
    }
}

/// What a person asked to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestsAsked {
    /// The tests for a line of a file (from the project's root, the line from 1).
    Here { file: PathBuf, line: u32 },
    /// The file's tests: its own, or its pair's.
    File { file: PathBuf },
    /// Every test, by the file's language's `run_all` (with no file, the one language that
    /// sets it).
    All { file: Option<PathBuf> },
    /// The last run again.
    Last,
    /// The tests that failed in the last run.
    Failed,
}

/// A run ready to start.
#[derive(Debug, Clone)]
pub struct PlannedRun {
    pub title: String,
    /// The language whose `[test]` runs it.
    pub language: String,
    /// What was asked, kept with the run.
    pub request: RunRequest,
    /// The files it covers, from the root with `/`: whose unsaved changes it would not run.
    pub covered: Vec<String>,
    pub command: TestCommand,
    /// The folder it starts in.
    pub dir: PathBuf,
    pub timeout: Option<Duration>,
    pub reading: Reading,
    pub unsaved: Vec<String>,
}

/// How a run's output is read: line by line, or from a report at its end, and where a
/// failure's lines name its place.
#[derive(Debug, Clone)]
pub struct Reading {
    pub lines: Option<OutputLines>,
    pub report: Option<PathBuf>,
    pub failures: FailurePatterns,
}

impl Reading {
    /// From `format` and its keys. `format` is required: a run whose results could not be
    /// read would say nothing.
    fn of(table: &TestTable, language: &str) -> Result<Reading, String> {
        let patterns = table.lines.clone().unwrap_or_default();
        let compiled = |key: &str, pattern: &Option<String>| {
            pattern
                .as_ref()
                .map(|pattern| regex::Regex::new(pattern))
                .transpose()
                .map_err(|e| bad_key_text(language, &format!("lines.{key}"), &e.to_string()))
        };
        let failures = FailurePatterns {
            location: compiled("location", &patterns.location)?,
            not_message: compiled("not_message", &patterns.not_message)?,
        };
        match table.format {
            None => Err(no_format_text(language)),
            Some(OutputFormat::Lines) => Ok(Reading {
                lines: Some(OutputLines::new(&patterns).map_err(|bad| {
                    bad_key_text(language, &format!("lines.{}", bad.key), &bad.why)
                })?),
                report: None,
                failures,
            }),
            Some(OutputFormat::JunitXml) => Ok(Reading {
                lines: None,
                report: Some(plain_report(
                    table
                        .report
                        .as_deref()
                        .ok_or_else(|| no_report_text(language))?,
                    language,
                )?),
                failures,
            }),
        }
    }
}

/// `[test] report` as a path inside the folder the run starts in: relative, no `..`. It is
/// removed before each run and read after it, so it must never name a file elsewhere.
fn plain_report(report: &str, language: &str) -> Result<PathBuf, String> {
    inside_project(report).map_err(|_| report_outside_text(language, report))
}

/// What a run tells its watcher as it goes.
#[derive(Debug, Clone)]
pub enum RunEvent<'a> {
    /// A line of output, as printed.
    Line(&'a str),
    /// A test's result, as soon as a line says it.
    Result(HeardResult),
}

/// `workout_test.rs · 2 tests for Workout::add_set`, `all tests`, `the 2 tests that failed`.
fn title_of(scope: &RunScope) -> String {
    match scope {
        RunScope::Chosen(chosen) => format!(
            "{} · {}",
            file_name(&chosen.tests_file),
            why_chosen_text(chosen)
        ),
        RunScope::All => "all tests".to_string(),
        RunScope::Again { ids, .. } if ids.len() == 1 => "the test that failed".to_string(),
        RunScope::Again { ids, .. } => format!("the {} tests that failed", ids.len()),
    }
}

/// The test file a scope runs, when it runs one: where `[test] root` looks from.
fn tests_file_of(scope: &RunScope) -> Option<&Path> {
    match scope {
        RunScope::Chosen(chosen) => Some(&chosen.tests_file),
        RunScope::Again { expected, .. } => expected.first().map(|test| Path::new(&test.file)),
        RunScope::All => None,
    }
}

/// A file a run would read or name, when it is a plain path inside the project (relative, no
/// `..`): the state file and the tables are the project's, and may say anything.
fn inside_project(file: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(file);
    let plain = path
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)));
    match plain && !file.is_empty() {
        true => Ok(path),
        false => Err(outside_the_project_text(file)),
    }
}

/// The files a run covers: the test file and the code file it is for.
fn covered_by(scope: &RunScope) -> Vec<String> {
    match scope {
        RunScope::Chosen(chosen) => {
            let files = [&chosen.tests_file, &chosen.code_file].map(|file| forward_slashes(file));
            files.into_iter().fold(Vec::new(), |mut covered, file| {
                if !covered.contains(&file) {
                    covered.push(file);
                }
                covered
            })
        }
        RunScope::All => Vec::new(),
        RunScope::Again { expected, .. } => expected.iter().map(|test| test.file.clone()).collect(),
    }
}

// The sentences.

const NO_LAST_RUN: &str = "no tests have run in this project yet";

const NONE_FAILED: &str = "no test failed in the last run";

const NO_RUN_ALL: &str =
    "no language sets [test] run_all: add it to .sorcerer/languages/<name>/language.toml";

/// `lang_a and lang_b set [test] run_all: name a file to say which`.
fn several_run_all_text(languages: &[&Language]) -> String {
    let names: Vec<&str> = languages
        .iter()
        .map(|language| language.name.as_str())
        .collect();
    format!(
        "{} set [test] run_all: name a file to say which",
        names.join(" and ")
    )
}

fn report_through_a_link_text(report: &Path) -> String {
    format!(
        "[test] report `{}` leads out of the project through a link: nothing runs",
        forward_slashes(report)
    )
}

fn report_outside_text(language: &str, report: &str) -> String {
    format!(
        "[test] report for {language} is `{report}`: it must be a relative path with no `..`, \
         inside the folder the run starts in"
    )
}

fn outside_the_project_text(file: &str) -> String {
    format!("`{file}` is not a path inside this project (relative, with no `..`): nothing runs")
}

fn no_language_text(file: &Path) -> String {
    format!("no language covers {}", forward_slashes(file))
}

fn no_tests_for_text(language: &str) -> String {
    format!(
        "{language} names no test file: set [test] tests_for in \
         .sorcerer/languages/{language}/language.toml (or take a pack that does)"
    )
}

fn outside_dir_replace_text(file: &Path, language: &str) -> String {
    format!(
        "{} is outside the folders {language}'s [test] dir_replace moves, so it has no test file",
        forward_slashes(file)
    )
}

fn no_format_text(language: &str) -> String {
    format!(
        "[test] format is missing for {language}: \"lines\" (with [test.lines]) or \"junit-xml\" \
         (with report)"
    )
}

fn no_report_text(language: &str) -> String {
    format!(
        "[test] report is missing for {language}: format = \"junit-xml\" reads the report it names"
    )
}

fn bad_key_text(language: &str, key: &str, why: &str) -> String {
    format!("[test] {key} for {language}: {why}")
}
