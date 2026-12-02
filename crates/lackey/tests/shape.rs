//! A file's shape through the real grammars: what lackey's cutting is given.

mod support;

use std::path::Path;

use lackey::adapters::grammar_syntax::GrammarSyntax;
use lackey::domain::cutting::{CommentPlace, Shape};
use lackey::ports::syntax::Syntax;
use support::*;

fn syntax_of(project: &TempProject) -> GrammarSyntax {
    GrammarSyntax {
        languages: open_with_vendored_grammars(&project.root)
            .unwrap()
            .languages,
        cache: test_cache(),
    }
}

#[test]
fn a_file_whose_grammar_does_not_load_is_shaped_as_prose() {
    let project = TempProject::with(&[(
        ".sorcerer/languages/notes/language.toml",
        "files = [\"**/*.notes\"]\ngrammar = { path = \"missing\" }\ncomment = \"#\"\n",
    )]);
    let shape = syntax_of(&project).shape(Path::new("a.notes"), "Why?\n");
    assert_eq!(shape, Shape::default());
}

#[test]
fn prose_and_headings_come_from_the_languages_captures() {
    // a Python comment stands in for a heading and a string for a paragraph
    let project = TempProject::with(&[(
        ".sorcerer/languages/python/queries/prose.scm",
        "(module (expression_statement (string) @prose))\n(module (comment) @heading)\n",
    )]);
    let text = "# Title\n\"\"\"A paragraph\nof two lines.\"\"\"\n";
    let shape = syntax_of(&project).shape(Path::new("a.py"), text);
    assert!(shape.has_language);
    let lines = |spans: &[sorcerer_core::domain::unit::Span]| -> Vec<(u32, u32)> {
        spans.iter().map(|s| (s.start, s.end)).collect()
    };
    assert_eq!(lines(&shape.headings), [(1, 1)]);
    assert_eq!(lines(&shape.prose), [(2, 3)]);
}

/// The comments of a Rust file's shape, as (first line, last line, place).
fn rust_comments(text: &str) -> Vec<(u32, u32, CommentPlace)> {
    let project = TempProject::with(&[]);
    let shape = syntax_of(&project).shape(Path::new("src/lib.rs"), text);
    assert!(shape.has_language);
    shape
        .comments
        .iter()
        .map(|comment| (comment.lines.start, comment.lines.end, comment.place))
        .collect()
}

/// The file a person typed a question into during the trial: a doc comment, a blank line, and
/// the question after the code on line 7.
const DOC_THEN_QUESTION: &str = "\
//! Workout: the root of one aggregate.
//!
//! Its owned parts are written here by hand.
//! Run `spellbook model Workout` to see
//! what spellbook reads from this file.

use chrono::NaiveDate; // why is this not working
";

#[test]
fn a_line_comment_ends_on_its_own_line() {
    let own = CommentPlace::OwnLines;
    let mut wanted: Vec<_> = (1..=5).map(|line| (line, line, own)).collect();
    wanted.push((7, 7, CommentPlace::BesideCode));
    assert_eq!(rust_comments(DOC_THEN_QUESTION), wanted);
}

#[test]
fn a_file_with_crlf_line_endings_is_read_the_same() {
    let crlf = DOC_THEN_QUESTION.replace('\n', "\r\n");
    assert_eq!(rust_comments(&crlf), rust_comments(DOC_THEN_QUESTION));
}

#[test]
fn a_comment_that_ends_partway_along_a_line_keeps_its_line() {
    let text = "/* one line */\nfn a() {}\n/* two\n   lines */ fn b() {}\n";
    assert_eq!(
        rust_comments(text),
        [
            (1, 1, CommentPlace::OwnLines),
            (3, 4, CommentPlace::BesideCode)
        ]
    );
}

#[test]
fn a_comment_alone_on_a_line_in_a_body_is_on_its_own_lines() {
    let text = "fn a() {\n    // why?\n    let x = 1; /* one */\n}\n";
    assert_eq!(
        rust_comments(text),
        [
            (2, 2, CommentPlace::OwnLines),
            (3, 3, CommentPlace::BesideCode)
        ]
    );
}

#[test]
fn a_byte_order_mark_is_not_code() {
    let text = "\u{feff}// one\n// two\n";
    let own = CommentPlace::OwnLines;
    assert_eq!(rust_comments(text), [(1, 1, own), (2, 2, own)]);
}
