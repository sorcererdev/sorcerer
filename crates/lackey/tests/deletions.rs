//! Deleting lines through the real grammars: a deletion leaves nothing of the person's to ask
//! about, so it cuts no region, wherever it is. 2026-12-04: deleting a question and lackey's
//! answer made a region of the untouched code after them, and a deletion inside a comment would
//! have sent the rest of it (an old `TODO`, a doc comment, lackey's own answer) to Jev.

mod support;

use std::path::Path;

use lackey::adapters::grammar_syntax::GrammarSyntax;
use lackey::domain::cutting::{persons_changed_lines, regions_of};
use lackey::domain::region::Region;
use lackey::ports::syntax::Syntax;
use support::*;

/// The regions lackey cuts from the person's edit of a file, through its language's grammar.
fn regions_cut(file: &str, before: &str, after: &str) -> Vec<Region> {
    let project = TempProject::with(&[]);
    let syntax = GrammarSyntax {
        languages: open_with_vendored_grammars(&project.root)
            .unwrap()
            .languages,
        cache: test_cache(),
    };
    let shape = syntax.shape(Path::new(file), after);
    assert!(shape.has_language, "no grammar read {file}");
    let changed = persons_changed_lines(before, after, &[]);
    regions_of(file, after, &changed, &shape)
}

/// Each edit's regions, as `place lines: text`, for an assertion that names the edit.
fn cut_by_edit(file: &str, edits: &[(&str, &str, &str)]) -> Vec<(String, Vec<String>)> {
    edits
        .iter()
        .map(|(edit, before, after)| {
            let regions = regions_cut(file, before, after)
                .iter()
                .map(|region| {
                    format!(
                        "{:?} {}-{}: {}",
                        region.place, region.lines.start, region.lines.end, region.text
                    )
                })
                .collect();
            ((*edit).to_string(), regions)
        })
        .collect()
}

fn no_regions(cut: &[(String, Vec<String>)]) -> bool {
    cut.iter().all(|(_, regions)| regions.is_empty())
}

#[test]
fn deleting_rust_lines_cuts_no_region() {
    let doc = "/// Answers a saved file.\n";
    let question = "/// Why is it called that?\n";
    let answer = "// It runs on save.\n// \u{2014} lackey \u{b7} sonnet \u{b7} $0.02\n";
    let example = "/// Example: a claim the code does not do offers a task.\n";
    let code = "pub fn answer_saved() {}\n";
    let cart = |middle: &str| {
        format!(
            "fn f() {{\n    // Set up the cart.\n{middle}    // TODO: add tax here\n    total(cart)\n}}\n"
        )
    };
    let edits = [
        (
            "the question and its answer, before code",
            [doc, question, answer, code].concat(),
            [doc, code].concat(),
        ),
        (
            "the question, its answer kept",
            [doc, question, answer, code].concat(),
            [doc, answer, code].concat(),
        ),
        (
            "the question and its answer, from the middle of a doc comment",
            [doc, question, answer, example, code].concat(),
            [doc, example, code].concat(),
        ),
        (
            "code between two comments",
            cart("    let cart = Cart::new();\n"),
            cart(""),
        ),
        (
            "a function between two comments",
            "// Old helper.\nfn old() {}\n// TODO: make this async\nfn new() {}\n".to_string(),
            "// Old helper.\n// TODO: make this async\nfn new() {}\n".to_string(),
        ),
    ];
    let edits: Vec<(&str, &str, &str)> = edits
        .iter()
        .map(|(edit, before, after)| (*edit, before.as_str(), after.as_str()))
        .collect();
    let cut = cut_by_edit("src/lib.rs", &edits);
    assert!(no_regions(&cut), "{cut:#?}");
    // the same file still cuts what the person types
    let typed = regions_cut("src/lib.rs", code, &[question, code].concat());
    assert_eq!(typed.len(), 1, "{typed:?}");
}

#[test]
fn deleting_python_lines_cuts_no_region() {
    let question = "    # why is the tax not in here?\n";
    let answer =
        "    # Tax is added at checkout.\n    # \u{2014} lackey \u{b7} sonnet \u{b7} $0.02\n";
    let total = |middle: &str| format!("def total(cart):\n{middle}    return sum(cart)\n");
    let docstring = |middle: &str| {
        format!(
            "def total(cart):\n    \"\"\"Add the cart up.\n{middle}    Example: a claim the code does not do offers a task.\n    \"\"\"\n    return sum(cart)\n"
        )
    };
    let edits = [
        (
            "the question and its answer, before code",
            total(&[question, answer].concat()),
            total(""),
        ),
        (
            "the question, its answer kept",
            total(&[question, answer].concat()),
            total(answer),
        ),
        (
            "a question from the middle of a docstring",
            docstring("    Why is it called total?\n"),
            docstring(""),
        ),
        (
            "code between two comments",
            "# set up\ncart = Cart()\n# TODO: add tax\nprint(total(cart))\n".to_string(),
            "# set up\n# TODO: add tax\nprint(total(cart))\n".to_string(),
        ),
    ];
    let edits: Vec<(&str, &str, &str)> = edits
        .iter()
        .map(|(edit, before, after)| (*edit, before.as_str(), after.as_str()))
        .collect();
    let cut = cut_by_edit("src/cart.py", &edits);
    assert!(no_regions(&cut), "{cut:#?}");
    let typed = regions_cut("src/cart.py", &total(""), &total(question));
    assert_eq!(typed.len(), 1, "{typed:?}");
}
