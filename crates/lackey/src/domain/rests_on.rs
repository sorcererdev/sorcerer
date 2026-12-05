//! The code a claim's verdict rested on, as it was when the verdict was given, so a verdict
//! is checked again once that code changes.

use std::path::Path;

use serde::{Deserialize, Serialize};
use sorcerer_core::domain::fingerprint::{Fingerprint, fingerprint};
use sorcerer_core::domain::unit::Span;
use sorcerer_core::ports::view::CodebaseView;

/// One piece of code a verdict rests on: some lines of a file, or the whole file, and their
/// fingerprint when the verdict was given.
///
/// Example: a verdict resting on lines 12 to 30 of `src/orders.py` keeps those lines and
/// their fingerprint; editing line 40 of that file leaves it unchanged, editing line 20 does not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestsOn {
    /// The file, relative to the project root, with `/`.
    pub file: String,
    /// The lines the verdict rests on; none when it rests on the whole file.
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
            print: fingerprint(text, every_line(text)),
        }
    }

    /// Whether the code reads now as it did when the verdict was given. A file that cannot be
    /// read now (deleted, or not text) has changed.
    pub fn is_unchanged_in(&self, view: &dyn CodebaseView) -> bool {
        let Ok(text) = view.text(Path::new(&self.file)) else {
            return false;
        };
        let lines = self.lines.unwrap_or_else(|| every_line(&text));
        fingerprint(&text, lines) == self.print
    }
}

fn every_line(text: &str) -> Span {
    Span {
        start: 1,
        end: u32::try_from(text.lines().count())
            .unwrap_or(u32::MAX - 1)
            .max(1),
    }
}
