//! A run's results as drawn lines: each line's text, the parts of it to colour (by role, never
//! by colour, so each editor picks its own), the place Enter goes to, and how many lines fold
//! under it. One drawing serves the command line, Neovim's results buffer and VS Code's
//! results document, so a pack's runner never needs editor code.
//!
//! ```text
//! workout_test.rs · 2 tests for Workout::add_set    1 failed · 1 passed · 4.2 s
//!
//!   ✗ add_set_refuses_a_negative_weight             workout_test.rs:41
//!       assertion `left == right` failed
//!       ▸ output (12 lines)
//!   ✔ add_set_appends
//!
//!   ▸ all output (57 lines)
//! ```
//!
//! Nothing is cut: long output is folded, never shortened.

use serde::Serialize;

use super::test_run::{RunEnded, TestPlace, TestResult, TestRun, TestStatus};
use super::tests_for_place::file_name;

/// What a part of a line is, for the editor to colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Passed,
    Failed,
    Broken,
    Skipped,
    Name,
    Message,
    Location,
    Output,
    Dim,
    Key,
}

/// A coloured part of a line, in UTF-16 code units from the line's start (as the language
/// server protocol counts columns): `start` included, `end` not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RoleSpan {
    pub start: usize,
    pub end: usize,
    pub role: Role,
}

/// One drawn line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ViewLine {
    pub text: String,
    pub spans: Vec<RoleSpan>,
    /// Where Enter on this line goes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<TestPlace>,
    /// How many of the lines after this one fold under it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fold: Option<usize>,
}

/// Where the view is drawn. An editor's buffer ends with the line of keys and holds the whole
/// output (folded); the command line has printed the output as it came, so the view leaves it
/// out and has no keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewFor {
    Editor,
    Terminal,
}

/// A line made of coloured parts, put together left to right.
#[derive(Default)]
struct LineBuilder {
    text: String,
    spans: Vec<RoleSpan>,
    target: Option<TestPlace>,
    fold: Option<usize>,
}

impl LineBuilder {
    fn plain(mut self, text: &str) -> LineBuilder {
        self.text.push_str(text);
        self
    }

    fn part(mut self, text: &str, role: Role) -> LineBuilder {
        let start = utf16_len(&self.text);
        self.text.push_str(text);
        self.spans.push(RoleSpan {
            start,
            end: start + utf16_len(text),
            role,
        });
        self
    }

    /// Spaces up to the column (in characters), at least two.
    fn padded_to(self, column: usize) -> LineBuilder {
        let width = self.text.chars().count();
        let gap = column.saturating_sub(width).max(2);
        self.plain(&" ".repeat(gap))
    }

    /// The text without the spaces at its end.
    fn trimmed(mut self) -> LineBuilder {
        self.text.truncate(self.text.trim_end().len());
        self
    }

    fn target(self, target: Option<TestPlace>) -> LineBuilder {
        LineBuilder { target, ..self }
    }

    fn fold(self, fold: usize) -> LineBuilder {
        LineBuilder {
            fold: Some(fold),
            ..self
        }
    }

    fn line(self) -> ViewLine {
        ViewLine {
            text: self.text,
            spans: self.spans,
            target: self.target,
            fold: self.fold,
        }
    }
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The view of a run that has not ended: its header saying it is running, and the lines heard
/// so far (more are appended with [`output_line`]).
pub fn running_view(
    title: &str,
    heard: &[String],
    project_file: &dyn Fn(&str) -> Option<String>,
) -> Vec<ViewLine> {
    let header = LineBuilder::default()
        .part(title, Role::Name)
        .plain("    ")
        .part("running…", Role::Dim)
        .line();
    [header, LineBuilder::default().line()]
        .into_iter()
        .chain(heard.iter().map(|line| output_line(line, "", project_file)))
        .collect()
}

/// A line of the runner's output, indented, its first `path:line` that names a project file
/// made its target.
///
/// Example: `  thread 't' panicked at src/a.ext:4:5:` with `src/a.ext` a project file goes to
/// line 4 of it.
pub fn output_line(
    line: &str,
    indent: &str,
    project_file: &dyn Fn(&str) -> Option<String>,
) -> ViewLine {
    LineBuilder::default()
        .plain(indent)
        .part(line, Role::Output)
        .target(place_named_in(line, project_file))
        .line()
}

/// The first `path:line` in the text whose path is a project file.
fn place_named_in(text: &str, project_file: &dyn Fn(&str) -> Option<String>) -> Option<TestPlace> {
    text.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '\'' | '"' | ',' | '`'))
        .find_map(|word| {
            let mut parts = word.split(':');
            let path = parts.next()?;
            let line = parts.next()?.parse().ok()?;
            Some(TestPlace {
                file: project_file(path)?,
                line,
            })
        })
}

/// The whole view of a run that has ended.
///
/// Example: a run of two tests, one failed, gives the header with `1 failed · 1 passed ·
/// 4.2 s`, a blank line, the failure with its message and its folded output, the test that
/// passed, a blank line and the folded whole output.
pub fn results_view(
    run: &TestRun,
    drawn_for: ViewFor,
    project_file: &dyn Fn(&str) -> Option<String>,
) -> Vec<ViewLine> {
    let mut lines = vec![header_line(run)];
    lines.extend(unsaved_line(run));
    lines.push(LineBuilder::default().line());
    let output = match drawn_for {
        ViewFor::Editor => run.output.as_slice(),
        ViewFor::Terminal => &[],
    };
    match &run.ended {
        RunEnded::Broken { why } => lines.extend(broken_lines(output, why, project_file)),
        _ => lines.extend(result_lines(run, output, project_file)),
    }
    if drawn_for == ViewFor::Editor {
        lines.push(LineBuilder::default().line());
        lines.push(keys_line());
    }
    lines
}

fn header_line(run: &TestRun) -> ViewLine {
    let left = LineBuilder::default().part(&run.title, Role::Name);
    let column = run.title.chars().count() + 4;
    summary_parts(run, left.padded_to(column)).line()
}

/// `1 failed · 1 passed · 4.2 s`, `broken`, `stopped`, `no tests ran`.
fn summary_parts(run: &TestRun, line: LineBuilder) -> LineBuilder {
    let seconds = format!("{:.1} s", run.seconds);
    match &run.ended {
        RunEnded::Broken { .. } => line.part("broken", Role::Broken),
        RunEnded::Stopped => line.part("stopped", Role::Dim),
        RunEnded::TimedOut { seconds } => {
            line.part(&format!("stopped after {seconds} s"), Role::Broken)
        }
        RunEnded::NoTestsRan if !run.expected.is_empty() => {
            line.part(NO_TEST_MATCHED, Role::Broken)
        }
        RunEnded::NoTestsRan => line.part("no tests ran", Role::Dim),
        RunEnded::Passed | RunEnded::Failed => {
            let counts = [
                (TestStatus::Failed, "failed", Role::Failed),
                (TestStatus::Passed, "passed", Role::Passed),
                (TestStatus::Skipped, "skipped", Role::Skipped),
            ];
            counts
                .into_iter()
                .filter(|(status, _, _)| run.count(*status) > 0)
                .fold(line, |line, (status, word, role)| {
                    line.part(&format!("{} {word}", run.count(status)), role)
                        .part(" · ", Role::Dim)
                })
                .part(&seconds, Role::Dim)
        }
    }
}

/// `unsaved changes in workout.rs were not run`, when the run covered unsaved files.
fn unsaved_line(run: &TestRun) -> Option<ViewLine> {
    (!run.unsaved.is_empty()).then(|| {
        LineBuilder::default()
            .part(&unsaved_text(&run.unsaved), Role::Dim)
            .line()
    })
}

/// `broken: <why>`, then the whole output, unfolded.
fn broken_lines(
    output: &[String],
    why: &str,
    project_file: &dyn Fn(&str) -> Option<String>,
) -> Vec<ViewLine> {
    let first = LineBuilder::default()
        .plain("  ")
        .part("broken: ", Role::Broken)
        .part(why, Role::Message)
        .line();
    std::iter::once(first)
        .chain(
            output
                .iter()
                .map(|line| output_line(line, "    ", project_file)),
        )
        .collect()
}

/// Failures first, then the others, then the whole output folded.
fn result_lines(
    run: &TestRun,
    output: &[String],
    project_file: &dyn Fn(&str) -> Option<String>,
) -> Vec<ViewLine> {
    let failed = run
        .results
        .iter()
        .filter(|r| r.status == TestStatus::Failed);
    let others = run
        .results
        .iter()
        .filter(|r| r.status != TestStatus::Failed);
    let width = run
        .results
        .iter()
        .map(|result| result.label.chars().count())
        .max()
        .unwrap_or(0)
        + 6;
    let mut lines: Vec<ViewLine> = failed
        .chain(others)
        .flat_map(|result| result_lines_of(result, width, project_file))
        .collect();
    if !output.is_empty() {
        lines.push(LineBuilder::default().line());
        lines.extend(folded("  ", "all output", output, "    ", project_file));
    }
    lines
}

/// One test's line, and for a failure its message and its folded output.
fn result_lines_of(
    result: &TestResult,
    width: usize,
    project_file: &dyn Fn(&str) -> Option<String>,
) -> Vec<ViewLine> {
    let (mark, role) = match result.status {
        TestStatus::Passed => ("✔", Role::Passed),
        TestStatus::Failed => ("✗", Role::Failed),
        TestStatus::Skipped => ("○", Role::Skipped),
    };
    let first = LineBuilder::default()
        .plain("  ")
        .part(mark, role)
        .plain(" ")
        .part(&result.label, Role::Name);
    let first = match (&result.place, result.status) {
        (Some(place), TestStatus::Failed) => first
            .padded_to(width)
            .part(&place_text(place), Role::Location),
        _ => first,
    }
    .target(result.place.clone())
    .line();
    if result.status != TestStatus::Failed {
        return vec![first];
    }
    let message = result.message.iter().map(|line| {
        LineBuilder::default()
            .plain("      ")
            .part(line, Role::Message)
            .target(result.place.clone())
            .line()
    });
    std::iter::once(first)
        .chain(message)
        .chain(folded(
            "      ",
            "output",
            &result.lines,
            "        ",
            project_file,
        ))
        .collect()
}

/// `▸ output (12 lines)` with the lines folded under it; nothing for no lines.
fn folded(
    indent: &str,
    what: &str,
    lines: &[String],
    line_indent: &str,
    project_file: &dyn Fn(&str) -> Option<String>,
) -> Vec<ViewLine> {
    if lines.is_empty() {
        return Vec::new();
    }
    let head = LineBuilder::default()
        .plain(indent)
        .part(&folded_text(what, lines.len()), Role::Dim)
        .fold(lines.len())
        .line();
    std::iter::once(head)
        .chain(
            lines
                .iter()
                .map(|line| output_line(line, line_indent, project_file)),
        )
        .collect()
}

fn keys_line() -> ViewLine {
    [
        ("⏎", "go to"),
        ("r", "run again"),
        ("f", "failed only"),
        ("x", "stop"),
        ("q", "close"),
    ]
    .into_iter()
    .fold(LineBuilder::default().plain("  "), |line, (key, does)| {
        line.part(key, Role::Key).plain(&format!(" {does}   "))
    })
    .trimmed()
    .line()
}

// The view's text.

/// A run of known tests that reported none: their ids are not what the runner calls them.
const NO_TEST_MATCHED: &str = "no tests ran: no test matched the ids it ran with ([test] test_id)";

/// `workout_test.rs:41`.
fn place_text(place: &TestPlace) -> String {
    format!(
        "{}:{}",
        file_name(std::path::Path::new(&place.file)),
        place.line
    )
}

/// `▸ output (12 lines)`, `▸ all output (1 line)`.
fn folded_text(what: &str, count: usize) -> String {
    match count {
        1 => format!("▸ {what} (1 line)"),
        _ => format!("▸ {what} ({count} lines)"),
    }
}

/// `unsaved changes in workout.rs and workout_test.rs were not run`.
fn unsaved_text(files: &[String]) -> String {
    let names: Vec<String> = files
        .iter()
        .map(|file| file_name(std::path::Path::new(file)))
        .collect();
    format!("unsaved changes in {} were not run", names.join(" and "))
}
