//! A file's shape from its language's grammar and queries: the comments `textobjects.scm`
//! captures (`@comment.outer`), the paragraphs and headings `prose.scm` captures (`@prose`,
//! `@heading`), the units, and which units do nothing yet (core's facts). No language is named
//! here: a language without the captures has no comments or prose, and a file no language
//! covers, or whose grammar fails, is prose.

use std::path::Path;
use std::sync::Arc;

use sorcerer_core::adapters::grammar::GrammarCache;
use sorcerer_core::domain::captures::{COMMENT, Captures, HEADING, PROSE};
use sorcerer_core::domain::facts::facts_of_units;
use sorcerer_core::domain::language::{CommentMarks, Languages, Loaded};
use sorcerer_core::domain::unit::{Span, lines_of, units_of};
use tree_sitter::Node;

use crate::domain::cutting::{CommentLines, CommentPlace, Shape, ShapeUnit};
use crate::ports::syntax::Syntax;

pub struct GrammarSyntax {
    pub languages: Languages,
    pub cache: GrammarCache,
}

impl GrammarSyntax {
    fn loaded_for(&self, file: &Path) -> Option<Arc<Loaded>> {
        let language = self.languages.for_path(file)?;
        self.languages.load(&language.name, &self.cache).ok()
    }
}

impl Syntax for GrammarSyntax {
    /// A file whose grammar does not load is shaped as one no language covers: prose.
    fn shape(&self, file: &Path, text: &str) -> Shape {
        let Some(loaded) = self.loaded_for(file) else {
            return Shape::default();
        };
        let Ok(Some(tree)) = loaded.parse(text) else {
            return Shape::default();
        };
        let captures = Captures::of(&loaded, &tree, text);
        Shape {
            comments: comments_of(&captures, text),
            prose: lines_captured_as(&captures, PROSE),
            headings: lines_captured_as(&captures, HEADING),
            units: units_with_stubs(&loaded, text),
            has_language: true,
        }
    }

    fn comment_marks(&self, file: &Path) -> Option<CommentMarks> {
        self.languages.for_path(file)?.comment_marks()
    }
}

/// Each comment the language captures, with its lines, whether it shares a line with code,
/// and the column it starts at.
fn comments_of(captures: &Captures, text: &str) -> Vec<CommentLines> {
    captures
        .nodes(&[COMMENT])
        .iter()
        .map(|node| comment_lines(node, text))
        .collect()
}

/// One comment of the shape. It is beside code when its first line holds text before it, or
/// its last line holds text after it; else it is on lines of its own. Only whitespace does not
/// count, so an indented comment, and a line ending `\r\n`, are still on their own lines. Its
/// column counts the characters before it on its first line.
///
/// Example: `use a; // why?` is beside code at column 7; `    // why?` alone is on its own
/// lines at column 4.
fn comment_lines(node: &Node, text: &str) -> CommentLines {
    let before = text_before_on_first_line(node, text);
    let after = text_after_on_last_line(node, text);
    let place = if before.trim().is_empty() && after.trim().is_empty() {
        CommentPlace::OwnLines
    } else {
        CommentPlace::BesideCode
    };
    CommentLines {
        lines: lines_of(node),
        place,
        column: before.chars().count() as u32,
    }
}

/// The text before a node on its first line. A byte-order mark at the start of the file is
/// not text: `str::trim` keeps it, and a file's first comment would read as beside code.
fn text_before_on_first_line<'t>(node: &Node, text: &'t str) -> &'t str {
    let start_of_line = node.start_byte() - node.start_position().column;
    text[start_of_line..node.start_byte()].trim_start_matches('\u{feff}')
}

/// The text after a node up to the end of its last line. A node that takes in its newline (it
/// ends at column 0 of the next line) has nothing after it.
fn text_after_on_last_line<'t>(node: &Node, text: &'t str) -> &'t str {
    let (start, end) = (node.start_position(), node.end_position());
    if end.column == 0 && end.row > start.row {
        return "";
    }
    let rest = &text[node.end_byte()..];
    rest.split('\n').next().unwrap_or_default()
}

/// The lines of each node captured under the name.
fn lines_captured_as(captures: &Captures, name: &str) -> Vec<Span> {
    captures.nodes(&[name]).iter().map(lines_of).collect()
}

fn units_with_stubs(loaded: &Loaded, text: &str) -> Vec<ShapeUnit> {
    let units = units_of(loaded, text).unwrap_or_default();
    let facts = facts_of_units(loaded, text, &units).unwrap_or_default();
    units
        .iter()
        .enumerate()
        .map(|(i, unit)| ShapeUnit {
            name: unit.name.clone(),
            lines: unit.span,
            is_stub: facts.get(i).is_some_and(|facts| facts.body_empty),
        })
        .collect()
}
