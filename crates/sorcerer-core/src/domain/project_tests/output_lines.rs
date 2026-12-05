//! Reading a runner's output line by line with `[test.lines]`'s patterns, as the lines arrive:
//! fed one line at a time, it says what each line means.
//!
//! A failure's own lines run from an `opens` line (group 1 the test) to the next `opens` or
//! `closes` line. Colour codes a runner sends anyway are taken out before a line is read.

use super::test_table::LinePatterns;

/// What one line of output means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    Passed(String),
    Failed(String),
    Skipped(String),
    /// The run could not start (it did not compile): the line that says so.
    Broken(String),
    /// A line of a failure's own lines, the `opens` line included.
    FailureLine {
        test: String,
        line: String,
    },
    /// A line with no meaning of its own.
    Other,
}

/// The patterns, compiled, and the failure whose lines are being read.
#[derive(Debug, Clone)]
pub struct OutputLines {
    passed: Option<regex::Regex>,
    failed: Option<regex::Regex>,
    skipped: Option<regex::Regex>,
    opens: Option<regex::Regex>,
    closes: Option<regex::Regex>,
    broken: Option<regex::Regex>,
    in_failure: Option<String>,
}

/// A pattern that does not compile, or one that is required and missing: the key and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadPattern {
    pub key: &'static str,
    pub why: String,
}

impl OutputLines {
    /// The reader for the patterns. `passed` and `failed` are required: without them no
    /// result could be read. The others are read only when given.
    pub fn new(patterns: &LinePatterns) -> Result<OutputLines, BadPattern> {
        Ok(OutputLines {
            passed: Some(required("passed", patterns.passed.as_ref())?),
            failed: Some(required("failed", patterns.failed.as_ref())?),
            skipped: optional("skipped", patterns.skipped.as_ref())?,
            opens: optional("opens", patterns.opens.as_ref())?,
            closes: optional("closes", patterns.closes.as_ref())?,
            broken: optional("broken", patterns.broken.as_ref())?,
            in_failure: None,
        })
    }

    /// What the line means; a failure's lines are known by the `opens` line before them.
    ///
    /// Example: with `passed = '^test (.+) ok$'` and the like, `test a::b ... ok` is `Passed("a::b")`;
    /// `---- a::c stdout ----` and the lines after it, up to `failures:`, are
    /// `FailureLine { test: "a::c", … }`.
    pub fn read(&mut self, line: &str) -> Heard {
        let line = without_colours(line);
        if let Some(test) = first_group(self.opens.as_ref(), &line) {
            self.in_failure = Some(test.clone());
            return Heard::FailureLine { test, line };
        }
        if matches_line(self.closes.as_ref(), &line) {
            self.in_failure = None;
            return Heard::Other;
        }
        if let Some(test) = &self.in_failure {
            return Heard::FailureLine {
                test: test.clone(),
                line,
            };
        }
        self.result_in(&line)
    }

    fn result_in(&self, line: &str) -> Heard {
        if let Some(name) = first_group(self.passed.as_ref(), line) {
            return Heard::Passed(name);
        }
        if let Some(name) = first_group(self.failed.as_ref(), line) {
            return Heard::Failed(name);
        }
        if let Some(name) = first_group(self.skipped.as_ref(), line) {
            return Heard::Skipped(name);
        }
        match matches_line(self.broken.as_ref(), line) {
            true => Heard::Broken(line.to_string()),
            false => Heard::Other,
        }
    }
}

fn required(key: &'static str, pattern: Option<&String>) -> Result<regex::Regex, BadPattern> {
    let pattern = pattern.ok_or_else(|| BadPattern {
        key,
        why: "is missing".into(),
    })?;
    compiled(key, pattern)
}

fn optional(
    key: &'static str,
    pattern: Option<&String>,
) -> Result<Option<regex::Regex>, BadPattern> {
    pattern.map(|pattern| compiled(key, pattern)).transpose()
}

fn compiled(key: &'static str, pattern: &str) -> Result<regex::Regex, BadPattern> {
    regex::Regex::new(pattern).map_err(|e| BadPattern {
        key,
        why: e.to_string(),
    })
}

/// Group 1 of the pattern over the line (the whole match when it has no group).
fn first_group(pattern: Option<&regex::Regex>, line: &str) -> Option<String> {
    let captures = pattern?.captures(line)?;
    let found = captures.get(1).or_else(|| captures.get(0))?;
    Some(found.as_str().trim().to_string())
}

fn matches_line(pattern: Option<&regex::Regex>, line: &str) -> bool {
    pattern.is_some_and(|pattern| pattern.is_match(line))
}

/// The line with terminal colour codes (`ESC [ … m` and the like) taken out, and a trailing
/// carriage return.
///
/// Example: `"\u{1b}[32mok\u{1b}[0m"` is `"ok"`.
pub fn without_colours(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        if chars.peek() == Some(&'[') {
            chars.next();
            for code in chars.by_ref() {
                if code.is_ascii_alphabetic() {
                    break;
                }
            }
        }
    }
    out.trim_end_matches('\r').to_string()
}

/// A place a failure's line names, by `[test.lines] location`: group 1 the path, group 2 the
/// line. `None` when the line names none.
///
/// Example: with `panicked at ([^ :]+):([0-9]+):[0-9]+:$`, `thread 't' panicked at
/// src/a.rs:41:5:` is `("src/a.rs", 41)`.
pub fn location_in(location: &regex::Regex, line: &str) -> Option<(String, u32)> {
    let captures = location.captures(line)?;
    let path = captures.get(1)?.as_str().to_string();
    let line = captures.get(2)?.as_str().parse().ok()?;
    Some((path, line))
}
