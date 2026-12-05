//! A run of tests as data: each line heard, each test's result, and how the run ended. A
//! [`RunTally`] is fed the runner's lines as they arrive and gives the [`TestRun`] at the end;
//! the last run is kept whole in `.sorcerer/state/tests/last.json` ([`LastRun`]).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::domain::versioned::Versioned;

use super::junit_report::{ReportedCase, ReportedOutcome};
use super::output_lines::{Heard, OutputLines, location_in, without_colours};
use super::test_command::ExpectedTest;

/// Where the last run is kept, under the project's state directory.
pub const LAST_RUN_STORE: &str = "tests/last.json";

/// Which stream a line came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    Out,
    Err,
}

/// How the runner's process ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessEnded {
    Exited {
        success: bool,
    },
    /// The person stopped it, or a new run replaced it.
    Stopped,
    /// It ran longer than `[test] timeout`, in seconds.
    TimedOut {
        seconds: u64,
    },
    /// It could not be started: the reason.
    CouldNotStart(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TestStatus {
    Passed,
    Failed,
    Skipped,
}

/// A place in a project file: the file from the project's root with `/`, the line from 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestPlace {
    pub file: String,
    pub line: u32,
}

/// One test's result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestResult {
    /// The name as the runner reported it.
    pub name: String,
    /// The name to show: the test's own name when the reported one is a test the run
    /// expected (`add_set_appends` for `app::workout::tests::add_set_appends`), else the
    /// reported name.
    pub label: String,
    pub status: TestStatus,
    /// A failure's own lines, as the runner printed them; none for a test that passed.
    pub lines: Vec<String>,
    /// The part of a failure's lines that says what went wrong: its first paragraph, after
    /// the line that names where it failed when one does (the runner's own `thread 't'
    /// panicked at …` is where the message starts, not part of it).
    pub message: Vec<String>,
    /// Where it failed (the failure's location), else where the test is; `None` when the
    /// name matches no test the run expected and its lines name no project file.
    pub place: Option<TestPlace>,
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum RunEnded {
    Passed,
    Failed,
    /// It could not start or compile: nothing was tested. The first line that says why.
    Broken {
        why: String,
    },
    NoTestsRan,
    Stopped,
    TimedOut {
        seconds: u64,
    },
}

/// What a run was asked for, kept with it so that "the last run again" asks the same of the
/// tables as they are now (and as trusted now). The command itself is never kept to be run
/// again: a project's state files are the project's, so a stored command would run without the
/// trust its `[test]` table needs.
///
/// Example: `Here { file: "src/a/b.ext", line: 9 }`; the failures of a run asked again are
/// `Ids { ids: ["a::b::tests::one"] }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum RunRequest {
    /// The tests for a line of a file (from the project's root with `/`, the line from 1).
    Here { file: String, line: u32 },
    /// A file's tests.
    File { file: String },
    /// Every test, by the language of the file (or the one language that sets `run_all`).
    All { file: Option<String> },
    /// Tests by the ids the runner reported them with, through `run_tests`.
    Ids { ids: Vec<String> },
}

/// A whole run: what ran and why, each result, and the whole output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TestRun {
    /// What ran, for the results' header: `workout_test.rs · 2 tests for Workout::add_set`.
    pub title: String,
    /// The language whose `[test]` ran it.
    pub language: String,
    /// What was asked: what "the last run again" asks again.
    pub request: RunRequest,
    /// The program and its arguments, as a record of what ran (never run again from here).
    pub command: Vec<String>,
    /// The folder it ran in, from the project's root (empty: the root).
    pub dir: String,
    /// The tests it was expected to report, with their ids: `--failed` runs these again.
    pub expected: Vec<ExpectedTest>,
    pub results: Vec<TestResult>,
    /// Every line printed, both streams, in the order heard.
    pub output: Vec<String>,
    pub ended: RunEnded,
    /// How long it took, in seconds.
    pub seconds: f64,
    /// The files it covered that had unsaved changes in the editor.
    pub unsaved: Vec<String>,
    /// When it ended, as RFC 3339.
    pub ended_at: String,
}

impl TestRun {
    /// How many tests ended with the status.
    pub fn count(&self, status: TestStatus) -> usize {
        self.results
            .iter()
            .filter(|result| result.status == status)
            .count()
    }

    /// The tests that failed.
    pub fn failed(&self) -> impl Iterator<Item = &TestResult> {
        self.results
            .iter()
            .filter(|result| result.status == TestStatus::Failed)
    }
}

/// The last run of the project, as `.sorcerer/state/tests/last.json` keeps it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LastRun {
    pub run: Option<TestRun>,
}

impl Versioned for LastRun {
    const VERSION: u32 = 2;
}

/// What is known of a run while it goes: fed each line, it keeps the output and each result
/// heard so far.
#[derive(Debug, Clone)]
pub struct RunTally {
    /// The line reader, for `format = "lines"`; none for a report read at the end.
    reader: Option<OutputLines>,
    failures: FailurePatterns,
    output: Vec<String>,
    /// Each test by its reported name, in the order first heard.
    results: Vec<TestResult>,
    broken: Option<String>,
    first_error_line: Option<String>,
}

/// What a failure's own lines are read with: `[test.lines] location` (its place) and
/// `not_message` (lines of its first paragraph that are the runner's advice, not the message).
#[derive(Debug, Clone, Default)]
pub struct FailurePatterns {
    pub location: Option<regex::Regex>,
    pub not_message: Option<regex::Regex>,
}

impl FailurePatterns {
    fn is_not_message(&self, line: &str) -> bool {
        self.not_message
            .as_ref()
            .is_some_and(|pattern| pattern.is_match(line))
    }
}

/// A test's status as soon as a line says it, for a progress line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeardResult {
    pub name: String,
    pub status: TestStatus,
}

impl RunTally {
    /// A tally reading lines with `reader` (none: the results come from a report), a
    /// failure's place and message read with `failures`.
    pub fn new(reader: Option<OutputLines>, failures: FailurePatterns) -> RunTally {
        RunTally {
            reader,
            failures,
            output: Vec::new(),
            results: Vec::new(),
            broken: None,
            first_error_line: None,
        }
    }

    /// Takes one line; answers the result it says, when it says one.
    pub fn heard(&mut self, line: &str, stream: Stream) -> Option<HeardResult> {
        let plain = without_colours(line);
        if stream == Stream::Err && self.first_error_line.is_none() && !plain.trim().is_empty() {
            self.first_error_line = Some(plain.clone());
        }
        self.output.push(plain.clone());
        let heard = self.reader.as_mut()?.read(&plain);
        match heard {
            Heard::Passed(name) => Some(self.set(name, TestStatus::Passed)),
            Heard::Failed(name) => Some(self.set(name, TestStatus::Failed)),
            Heard::Skipped(name) => Some(self.set(name, TestStatus::Skipped)),
            Heard::Broken(line) => {
                self.broken.get_or_insert(line);
                None
            }
            Heard::FailureLine { test, line } => {
                self.result_named(&test, TestStatus::Failed)
                    .lines
                    .push(line);
                None
            }
            Heard::Other => None,
        }
    }

    /// Every line heard so far.
    pub fn output(&self) -> &[String] {
        &self.output
    }

    fn set(&mut self, name: String, status: TestStatus) -> HeardResult {
        self.result_named(&name, status).status = status;
        HeardResult { name, status }
    }

    /// The result with the name, made with `first` when first heard: a failure's lines can
    /// come before or after its `failed` line, and a test known only by its failure's lines
    /// (its result line named it otherwise) failed, it did not pass.
    fn result_named(&mut self, name: &str, first: TestStatus) -> &mut TestResult {
        let at = match self.results.iter().position(|result| result.name == name) {
            Some(at) => at,
            None => {
                self.results.push(TestResult {
                    name: name.to_string(),
                    label: name.to_string(),
                    status: first,
                    lines: Vec::new(),
                    message: Vec::new(),
                    place: None,
                });
                self.results.len() - 1
            }
        };
        &mut self.results[at]
    }

    /// The results and how the run ended, once the process has: `report` holds the tests a
    /// JUnit report gave (read after the run), and `project_file` makes a path a failure
    /// names into a project file, or `None` when it is not one.
    ///
    /// The run failed when a test failed; else it is broken when a `broken` line was heard,
    /// or the runner exited with an error (its first line of error output says why); else no
    /// tests ran when none was heard; else it passed.
    pub fn ended(
        self,
        process: &ProcessEnded,
        report: Option<Vec<ReportedCase>>,
        expected: &[ExpectedTest],
        project_file: &dyn Fn(&str) -> Option<String>,
    ) -> (Vec<TestResult>, Vec<String>, RunEnded) {
        // A block read line by line starts with its `opens` line, which is no message; a
        // report's lines start with the failure's message.
        let (results, opening_lines) = match report {
            Some(cases) => (cases.into_iter().map(result_reported).collect(), 0),
            None => (self.results.clone(), 1),
        };
        let results = with_messages(results, &self.failures, opening_lines);
        let results = with_places(
            results,
            self.failures.location.as_ref(),
            expected,
            project_file,
        );
        let ended = self.how_it_ended(process, &results);
        (results, self.output, ended)
    }

    fn how_it_ended(&self, process: &ProcessEnded, results: &[TestResult]) -> RunEnded {
        let any_failed = results
            .iter()
            .any(|result| result.status == TestStatus::Failed);
        match process {
            ProcessEnded::Stopped => RunEnded::Stopped,
            ProcessEnded::TimedOut { seconds } => RunEnded::TimedOut { seconds: *seconds },
            ProcessEnded::CouldNotStart(why) => RunEnded::Broken { why: why.clone() },
            _ if any_failed => RunEnded::Failed,
            _ if self.broken.is_some() => RunEnded::Broken {
                why: self.broken.clone().unwrap_or_default(),
            },
            ProcessEnded::Exited { success: false } => RunEnded::Broken {
                why: self
                    .first_error_line
                    .clone()
                    .unwrap_or_else(|| EXITED_WITH_AN_ERROR.to_string()),
            },
            _ if results.is_empty() => RunEnded::NoTestsRan,
            _ => RunEnded::Passed,
        }
    }
}

/// The reason given for a runner that failed without a line on its error output.
const EXITED_WITH_AN_ERROR: &str = "the runner exited with an error and printed no reason";

fn result_reported(case: ReportedCase) -> TestResult {
    let status = match case.outcome {
        ReportedOutcome::Passed => TestStatus::Passed,
        ReportedOutcome::Failed => TestStatus::Failed,
        ReportedOutcome::Skipped => TestStatus::Skipped,
    };
    TestResult {
        label: case.name.clone(),
        name: case.name,
        status,
        lines: case.lines,
        message: Vec::new(),
        place: None,
    }
}

/// Each failure with its message (see [`TestResult::message`]); `opening_lines` are skipped
/// first.
fn with_messages(
    results: Vec<TestResult>,
    failures: &FailurePatterns,
    opening_lines: usize,
) -> Vec<TestResult> {
    results
        .into_iter()
        .map(|result| {
            let after_opening = result.lines.get(opening_lines..).unwrap_or_default();
            let start = failures
                .location
                .as_ref()
                .and_then(|location| {
                    after_opening
                        .iter()
                        .position(|line| location_in(location, line).is_some())
                })
                .map_or(0, |at| at + 1);
            let message = after_opening[start..]
                .iter()
                .take_while(|line| !line.trim().is_empty())
                .filter(|line| !failures.is_not_message(line))
                .map(|line| line.trim_end().to_string())
                .collect();
            TestResult { message, ..result }
        })
        .collect()
}

/// Each result with its place: a failure's location when one of its lines names a project
/// file, else the expected test whose id is the reported name.
fn with_places(
    results: Vec<TestResult>,
    location: Option<&regex::Regex>,
    expected: &[ExpectedTest],
    project_file: &dyn Fn(&str) -> Option<String>,
) -> Vec<TestResult> {
    let by_id: BTreeMap<&str, &ExpectedTest> = expected
        .iter()
        .map(|test| (test.id.as_str(), test))
        .collect();
    results
        .into_iter()
        .map(|result| {
            let located = location.and_then(|location| {
                result.lines.iter().find_map(|line| {
                    let (path, line) = location_in(location, line)?;
                    Some(TestPlace {
                        file: project_file(&path)?,
                        line,
                    })
                })
            });
            let expected = by_id.get(result.name.as_str());
            let declared = expected.map(|test| TestPlace {
                file: test.file.clone(),
                line: test.case.span.start,
            });
            TestResult {
                place: located.or(declared),
                label: expected.map_or(result.label.clone(), |test| test.case.name.clone()),
                ..result
            }
        })
        .collect()
}
