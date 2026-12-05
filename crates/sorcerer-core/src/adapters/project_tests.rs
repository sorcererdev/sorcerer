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
use crate::domain::project_tests::tests_for_place::{PairRead, Role, file_name, why_chosen_text};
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
            RunScope::All => Vec::new(),
        };
        let command = test_command(&tables, &scope, &cases_of_file)
            .map_err(|stop| command_stop_text(&stop))?;
        let reading = Reading::of(&table, &language.name)?;
        let dir = self.run_dir(&table, &scope);
        Ok(PlannedRun {
            title: title_of(&scope),
            command,
            dir,
            timeout: table.timeout.map(Duration::from_secs),
            reading,
            unsaved,
        })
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

/// A run ready to start.
#[derive(Debug, Clone)]
pub struct PlannedRun {
    pub title: String,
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

/// `workout_test.rs · 2 tests for Workout::add_set`, or `all tests`.
fn title_of(scope: &RunScope) -> String {
    match scope {
        RunScope::Chosen(chosen) => format!(
            "{} · {}",
            file_name(&chosen.tests_file),
            why_chosen_text(chosen)
        ),
        RunScope::All => "all tests".to_string(),
    }
}

// The sentences.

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
