//! The code a claim's verdict rested on, as it was when the verdict was given, so a verdict
//! is checked again once that code changes.

use std::path::Path;

use serde::{Deserialize, Serialize};
use sorcerer_core::domain::fingerprint::{Fingerprint, fingerprint};
use sorcerer_core::domain::unit::Span;
use sorcerer_core::ports::view::CodebaseView;

/// One piece of code a verdict rests on: some lines of a file, or the whole file, and the
/// fingerprint of that text when the verdict was given.
///
/// The code is followed by its text, not by its line numbers: a verdict resting on 19 lines
/// is unchanged while some 19 lines of the file still have the fingerprint, wherever they sit.
///
/// Example: a verdict resting on lines 12 to 30 of `src/orders.py`; a line added at the top
/// of the file moves them to 13 to 31 and leaves the verdict standing, editing a line inside
/// them does not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestsOn {
    /// The file, relative to the project root, with `/`.
    pub file: String,
    /// The lines the verdict rested on when it was given (only how many matter); none when it
    /// rests on the whole file.
    pub lines: Option<Span>,
    pub print: Fingerprint,
}

impl RestsOn {
    /// The lines of a file as it reads now.
    pub fn lines_of(file: &str, lines: Span, text: &str) -> RestsOn {
        RestsOn {
            file: file.to_string(),
            lines: Some(lines),
            print: fingerprint(text, lines),
        }
    }

    /// The whole file as it reads now.
    pub fn whole_file(file: &str, text: &str) -> RestsOn {
        RestsOn {
            file: file.to_string(),
            lines: None,
            print: fingerprint(text, Span::every_line_of(text)),
        }
    }

    /// Whether the code still reads as it did when the verdict was given: the whole file has
    /// the same fingerprint, or some run of as many lines as before does. A file that cannot be
    /// read now (deleted, or not text) has changed.
    pub fn is_unchanged_in(&self, view: &dyn CodebaseView) -> bool {
        let Ok(text) = view.text(Path::new(&self.file)) else {
            return false;
        };
        match self.lines {
            None => fingerprint(&text, Span::every_line_of(&text)) == self.print,
            Some(lines) => self.is_in_some_run_of(lines.line_count(), &text),
        }
    }

    fn is_in_some_run_of(&self, line_count: u32, text: &str) -> bool {
        let last_start = Span::every_line_of(text).end.saturating_sub(line_count) + 1;
        (1..=last_start).any(|start| {
            let run = Span {
                start,
                end: start + line_count - 1,
            };
            fingerprint(text, run) == self.print
        })
    }
}
