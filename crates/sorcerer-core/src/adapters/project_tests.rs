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
use crate::domain::project_tests::test_command::{
    CommandTables, RunScope, TestCommand, command_stop_text, test_command,
};
use crate::domain::project_tests::test_run::{
    HeardResult, LAST_RUN_STORE, LastRun, ProcessEnded, RunTally, TestRun,
};
use crate::domain::project_tests::test_table::{OutputFormat, TestTable, test_table};
use crate::domain::project_tests::tests_for_place::{
    Asked, Jump, PairRead, Role, file_name, jump_places, no_tests_text, tests_for_place,
    why_chosen_text,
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
        unsaved: Vec<String>,
    ) -> Result<PlannedRun, String> {
        let table = test_table(language).map_err(|e| e.to_string())?;
        let imports = imports_table(language).map_err(|e| e.to_string())?;
        let tables = CommandTables {
            language,
            test: &table,
            imports: &imports,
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
        let dir = self.run_dir(&table, &scope);
        Ok(PlannedRun {
            title: title_of(&scope),
            language: language.name.clone(),
            covered: covered_by(&scope),
            command,
            dir,
            timeout: table.timeout.map(Duration::from_secs),
            reading,
            unsaved,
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
            TestsAsked::All { file } => {
                let language = self.language_running_all(file.as_deref())?;
                self.plan(language, RunScope::All, Vec::new())
            }
            TestsAsked::Last => self.plan_last(),
            TestsAsked::Failed => self.plan_failed(),
        }
    }

    fn plan_place(&self, file: &Path, asked: Asked) -> Result<PlannedRun, String> {
        let pair = self.pair_of(file)?;
        let chosen = tests_for_place(&pair, asked).map_err(|no| no_tests_text(&no))?;
        let language = self.language_of(file)?;
        self.plan(language, RunScope::Chosen(chosen), Vec::new())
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

    /// The last run again, as it was made.
    fn plan_last(&self) -> Result<PlannedRun, String> {
        let last = self.last_run().ok_or(NO_LAST_RUN)?;
        let language = self.named_language(&last.language)?;
        let table = test_table(language).map_err(|e| e.to_string())?;
        Ok(PlannedRun {
            title: last.title.clone(),
            language: last.language.clone(),
            covered: last.expected.iter().map(|test| test.file.clone()).collect(),
            command: TestCommand {
                args: last.command.clone(),
                expected: last.expected.clone(),
            },
            dir: self.project.root.join(&last.dir),
            timeout: table.timeout.map(Duration::from_secs),
            reading: Reading::of(&table, &language.name)?,
            unsaved: Vec::new(),
        })
    }

    /// The tests that failed in the last run, by the names the runner reported them with.
    fn plan_failed(&self) -> Result<PlannedRun, String> {
        let last = self.last_run().ok_or(NO_LAST_RUN)?;
        let ids: Vec<String> = last.failed().map(|failed| failed.name.clone()).collect();
        if ids.is_empty() {
            return Err(NONE_FAILED.to_string());
        }
        let expected = last
            .expected
            .iter()
            .filter(|test| ids.contains(&test.id))
            .cloned()
            .collect();
        let language = self.named_language(&last.language)?;
        let planned = self.plan(language, RunScope::Again { ids, expected }, Vec::new())?;
        Ok(PlannedRun {
            dir: self.project.root.join(&last.dir),
            ..planned
        })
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
    fn run_dir(&self, table: &TestTable, scope: &RunScope) -> PathBuf {
        let root = &self.project.root;
        let (Some(markers), RunScope::Chosen(chosen)) = (&table.root, scope) else {
            return root.clone();
        };
        root.join(&chosen.tests_file)
            .ancestors()
            .skip(1)
            .take_while(|dir| dir.starts_with(root))
            .find(|dir| markers.iter().any(|marker| dir.join(marker).exists()))
            .map_or_else(|| root.clone(), Path::to_path_buf)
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
            planned.reading.location.clone(),
        );
        let process = runner.run(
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
        );
        let report = self.report_of(planned, &process);
        let project_file = |path: &str| self.project_file(&planned.dir, path);
        let (results, output, ended) =
            tally.ended(&process, report, &planned.command.expected, &project_file);
        let run = TestRun {
            title: planned.title.clone(),
            language: planned.language.clone(),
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

    /// The JUnit report's tests, for a run read that way that ran to its end. A report that
    /// is missing or unreadable gives no tests, and the run is judged by its exit.
    fn report_of(&self, planned: &PlannedRun, process: &ProcessEnded) -> Option<Vec<ReportedCase>> {
        let report = planned.reading.report.as_ref()?;
        if !matches!(process, ProcessEnded::Exited { .. }) {
            return None;
        }
        let text = std::fs::read_to_string(planned.dir.join(report)).ok()?;
        reported_cases(&text).ok()
    }

    /// A path the runner printed, as a project file from the root with `/`: tried from the
    /// folder the run started in, then from the root. `None` when no project file is there.
    ///
    /// Example: a run in the crate `crates/app` that prints `src/a.rs:4` names
    /// `crates/app/src/a.rs`.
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

    /// Keeps the run as the project's last; a store that cannot be written loses only that.
    fn keep(&self, run: &TestRun) {
        if let Ok(store) = Store::<LastRun>::in_project(&self.project, LAST_RUN_STORE) {
            let _ = store.update(|last| last.run = Some(run.clone()));
        }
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
fn role_of(table: &TestTable, language: &Language, file: &Path) -> Result<Role, String> {
    if table.tests_for.is_none() {
        return Err(no_tests_for_text(&language.name));
    }
    if let Some(code) = code_path_of(table, language, file).filter(|code| code != file) {
        return Ok(Role::Tests { code });
    }
    match tests_path_in(table, language, file).map_err(|e| e.to_string())? {
        Some(tests) if tests == file => Ok(Role::Both),
        Some(tests) => Ok(Role::Code { tests }),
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
    pub location: Option<regex::Regex>,
}

impl Reading {
    /// From `format` and its keys. `format` is required: a run whose results could not be
    /// read would say nothing.
    fn of(table: &TestTable, language: &str) -> Result<Reading, String> {
        let patterns = table.lines.clone().unwrap_or_default();
        let location = match &patterns.location {
            Some(pattern) => Some(
                regex::Regex::new(pattern)
                    .map_err(|e| bad_key_text(language, "lines.location", &e.to_string()))?,
            ),
            None => None,
        };
        match table.format {
            None => Err(no_format_text(language)),
            Some(OutputFormat::Lines) => Ok(Reading {
                lines: Some(OutputLines::new(&patterns).map_err(|bad| {
                    bad_key_text(language, &format!("lines.{}", bad.key), &bad.why)
                })?),
                report: None,
                location,
            }),
            Some(OutputFormat::JunitXml) => Ok(Reading {
                lines: None,
                report: Some(PathBuf::from(
                    table
                        .report
                        .clone()
                        .ok_or_else(|| no_report_text(language))?,
                )),
                location,
            }),
        }
    }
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

/// `rust and python set [test] run_all: name a file to say which`.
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
