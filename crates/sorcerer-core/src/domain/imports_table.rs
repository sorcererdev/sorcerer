//! `[imports]` in a language file: how an import's name and a project path name each other.
//!
//! ```toml
//! [imports]
//! resolve = ["src/{= path =}.ext", "src/{= path =}/mod.ext"]   # where an import's file may be
//! drop_first = ["crate"]                                     # leading words that are no folder
//! separator = "/"                                            # optional: between an import's words
//! ```
//!
//! conjure reads it forwards (an import to the file it names); the test runner reads it
//! backwards (a file to the name the code imports it by, which is what a test id is built
//! from).

use serde::Deserialize;

use crate::Result;
use crate::domain::language::Language;
use crate::domain::templates::{Piece, pieces};

/// `[imports]`: how an imported name becomes a project path.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ImportsTable {
    /// Templates over `{= path =}` (the import's words joined by `/`) and `{= dir =}` (the
    /// importing file's folder), tried in order. A `.` or `..` in the filled path is folded
    /// away (`booking/./models.ts` is `booking/models.ts`); a path that climbs out of the
    /// project is never looked at.
    pub resolve: Vec<String>,
    /// Leading words of an import that name no folder, such as `crate`.
    pub drop_first: Vec<String>,
    /// What separates an import's words, when it is not the language's unit separator: `/`
    /// for `./models/booking`.
    pub separator: Option<String>,
}

impl ImportsTable {
    /// What separates an import's words: `separator`, else the language's unit separator.
    pub fn word_separator<'a>(&'a self, lang: &'a Language) -> &'a str {
        self.separator.as_deref().unwrap_or(&lang.unit_separator)
    }

    /// The name the project's code imports a file by: `resolve` read backwards. Only a
    /// template made of text and one `{= path =}` can be read backwards (one that names
    /// `{= dir =}` is an import relative to the importer, which has no single name). Of the
    /// templates the file matches, the one that leaves the shortest path wins, since it is the
    /// one with the most of the file's path written out. `drop_first` words are not put back:
    /// the name is the one a test runner prints.
    ///
    /// Example: with `resolve = ["src/{= path =}.rs", "src/{= path =}/mod.rs"]` and `::` as
    /// the separator, `src/features/workouts/domain/workout.rs` is
    /// `features::workouts::domain::workout`, and `src/billing/mod.rs` is `billing` (the first
    /// template would make it `billing::mod`). A file under no template has no name: `None`.
    pub fn import_name_of(&self, lang: &Language, file: &str) -> Option<String> {
        self.resolve
            .iter()
            .filter_map(|template| path_words_in(template, file))
            .min_by_key(String::len)
            .map(|words| {
                words
                    .split('/')
                    .collect::<Vec<_>>()
                    .join(self.word_separator(lang))
            })
    }
}

/// The language's `[imports]` table; an unknown key is an error naming the language and table.
pub fn imports_table(lang: &Language) -> Result<ImportsTable> {
    lang.table("imports")
}

/// What `{= path =}` stands for when the file matches the template: the text before and after
/// it written out, and the path itself not empty. `None` for any other template (one with
/// `{= dir =}`, a filter, or two values).
///
/// Example: `src/{= path =}.rs` over `src/a/b.rs` is `a/b`; `{= path =}.ts` over `a/b.ts` is
/// `a/b`.
fn path_words_in(template: &str, file: &str) -> Option<String> {
    let parts = pieces(template).ok()?;
    let at = parts.iter().position(is_plain_path)?;
    let before = only_text(&parts[..at])?;
    let after = only_text(&parts[at + 1..])?;
    let words = file.strip_prefix(&before)?.strip_suffix(&after)?;
    (!words.is_empty()).then(|| words.to_string())
}

fn is_plain_path(piece: &Piece) -> bool {
    matches!(piece, Piece::Value { name: "path", filters } if filters.is_empty())
}

/// The pieces' text run together, or `None` when one of them is not text.
fn only_text(parts: &[Piece]) -> Option<String> {
    parts
        .iter()
        .map(|piece| match piece {
            Piece::Text(text) => Some(*text),
            _ => None,
        })
        .collect()
}
