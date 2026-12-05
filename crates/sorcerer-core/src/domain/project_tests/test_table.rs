//! `[test]` in a language file: where a file's tests live, what the runner calls a test, the
//! command for each scope, and how to read what the runner prints. No shipped language sets
//! it: a pack or the project does, in `.sorcerer/languages/<name>/language.toml`.
//!
//! ```toml
//! [test]
//! tests_for = "{= dir =}/{= stem =}_test.ext"   # where a file's tests live
//! dir_replace = ["src/main/", "src/test/"]      # optional: the tests' folder tree beside
//! test_id = "{= code_module =}::tests::{= name =}"
//! file_id = "{= code_module =}::tests::"
//! run_tests = ["runner", "--exact", "{= ids =}"]   # {= ids =}: one argument per test
//! run_file  = ["runner", "{= file_id =}"]
//! run_all   = ["runner"]
//! format = "lines"                                 # or "junit-xml", with report = "<path>"
//! root = ["Cargo.toml"]                            # optional: run in the nearest folder holding one
//! timeout = 600                                    # optional, seconds; no default
//!
//! [test.lines]
//! passed = '^test (.+) \.\.\. ok$'
//! failed = '^test (.+) \.\.\. FAILED$'
//! ```
//!
//! Every key is read strictly: one this table does not know is an error naming it, so a typo
//! is caught rather than ignored. No key fills itself in from another: a scope whose command
//! is missing is refused with a sentence naming the key (see `test_command`).

use serde::Deserialize;

use crate::Result;
use crate::domain::language::Language;

/// `[test]`: a language's tests, as a pack or the project declares them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct TestTable {
    /// A template over `{= dir =}` (the file's folder) and `{= stem =}` (its name without the
    /// extension). None: no test file is known for this language.
    pub tests_for: Option<String>,
    /// `[from, to]`: the tests live in a folder tree beside the code's, so `{= dir =}` is the
    /// file's folder with its first `from` replaced by `to`. A file whose folder holds no
    /// `from` has no known test file. None: `{= dir =}` is the file's own folder.
    pub dir_replace: Option<[String; 2]>,
    /// What the runner calls one test, over the slots of `test_command`
    /// (`{= code_module =}::tests::{= name =}`, `{= file =}::{= name =}`).
    pub test_id: Option<String>,
    /// What selects every test of one file, over the same slots but `name` and `groups`.
    pub file_id: Option<String>,
    /// The command that runs chosen tests; `{= ids =}` is one argument per test.
    pub run_tests: Option<Vec<String>>,
    /// The command that runs one file's tests; `{= file_id =}` is the file's id.
    pub run_file: Option<Vec<String>>,
    /// The command that runs every test.
    pub run_all: Option<Vec<String>>,
    /// How to read what the runner says: line by line, or its JUnit XML report.
    pub format: Option<OutputFormat>,
    /// With `format = "junit-xml"`: the report's path, from the folder the runner runs in.
    pub report: Option<String>,
    /// Marker files: the runner runs in the nearest folder above the test file holding one
    /// (a workspace's crate). None: it runs in the project's root.
    pub root: Option<Vec<String>>,
    /// Seconds after which a run is stopped. None: a run goes on until it ends or the person
    /// stops it.
    pub timeout: Option<u64>,
    /// With `format = "lines"`: the patterns its lines are read with.
    pub lines: Option<LinePatterns>,
}

/// How a runner's results are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum OutputFormat {
    /// Line by line, with `[test.lines]`'s patterns, as the lines arrive.
    #[serde(rename = "lines")]
    Lines,
    /// From the JUnit XML report the runner writes, once the run has ended.
    #[serde(rename = "junit-xml")]
    JunitXml,
}

/// `[test.lines]`: regular expressions over each line the runner prints. Group 1 of `passed`,
/// `failed`, `skipped` and `opens` is the test's name as the runner prints it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct LinePatterns {
    /// A test that passed.
    pub passed: Option<String>,
    /// A test that failed.
    pub failed: Option<String>,
    /// A test the runner did not run (ignored, skipped).
    pub skipped: Option<String>,
    /// The first line of a failure's own lines; they run to the next `opens` or `closes`.
    pub opens: Option<String>,
    /// The line after the last failure's own lines.
    pub closes: Option<String>,
    /// A place in a failure's lines: group 1 the path, group 2 the line.
    pub location: Option<String>,
    /// A line that says the run could not start (it did not compile): nothing was tested.
    pub broken: Option<String>,
    /// A line of a failure's first paragraph that is the runner's own advice, left out of the
    /// message (it stays in the failure's output).
    pub not_message: Option<String>,
}

/// The language's `[test]` table; an unknown key is an error naming the language and the table.
pub fn test_table(lang: &Language) -> Result<TestTable> {
    lang.table("test")
}
