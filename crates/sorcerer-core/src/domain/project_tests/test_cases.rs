//! Which parts of a file are tests: what the language's `queries/tests.scm` captures. No
//! shipped language has that file, since what marks a test (`#[test]`, `#[tokio::test]`, a
//! `test_` prefix, `it(…)`) is the project's choice of tools; a pack or the project adds it.
//!
//! The file captures `@test` (the whole test) with `@test.name` (its name), and may capture
//! `@test.group` with `@test.group.name` (a `describe`, a test class, a module of tests).

use crate::Result;
use crate::domain::captures::{Captures, TEST, TEST_GROUP, TEST_GROUP_NAME, TEST_NAME};
use crate::domain::language::{Language, Loaded};
use crate::domain::node_run::ByteRange;
use crate::domain::unit::{Span, lines_of};

/// The query file that says what a test is.
pub const TESTS_QUERY: &str = "tests.scm";

/// One test in a file.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TestCase {
    /// The test's own name, as `@test.name` captures it: `add_set_appends`.
    pub name: String,
    /// The names of the groups around it, the outermost first: `["Workout", "add_set"]` for a
    /// test inside `describe("add_set")` inside `describe("Workout")`.
    pub groups: Vec<String>,
    /// All its lines, attributes included when the query takes them in.
    pub span: Span,
    /// The names its calls call (`@reference.call`'s `@name`), each once, in file order:
    /// what tells which unit a test is for.
    pub calls: Vec<String>,
}

/// Whether the language says what a test is: it has a `queries/tests.scm`.
pub fn has_tests_query(lang: &Language) -> bool {
    lang.queries.contains_key(TESTS_QUERY)
}

/// The tests of a file, in file order. A file the parser gives up on has none.
///
/// Example: a file holding `#[test] fn add_set_appends() { w.add_set(s) }` on lines 3-4, with
/// a `tests.scm` that captures functions under `#[test]`, gives one test named
/// `add_set_appends`, lines 3-4, no groups, calling `add_set`.
pub fn test_cases_of(lang: &Loaded, text: &str) -> Result<Vec<TestCase>> {
    let Some(tree) = lang.parse(text)? else {
        return Ok(Vec::new());
    };
    let captures = Captures::of(lang, &tree, text);
    let groups = captures.named_by(TEST_GROUP, TEST_GROUP_NAME, text);
    let calls = captures.calls(text);
    Ok(captures
        .named_by(TEST, TEST_NAME, text)
        .into_iter()
        .map(|(test, name)| {
            let bytes = ByteRange::of(&test);
            TestCase {
                name,
                groups: names_holding(&groups, bytes),
                span: lines_of(&test),
                calls: names_inside(&calls, bytes),
            }
        })
        .collect())
}

/// The names of the nodes that hold the bytes and are not those bytes, outermost first.
fn names_holding(named: &[(tree_sitter::Node, String)], bytes: ByteRange) -> Vec<String> {
    named
        .iter()
        .filter(|(node, _)| {
            let outer = ByteRange::of(node);
            outer.contains(bytes) && outer != bytes
        })
        .map(|(_, name)| name.clone())
        .collect()
}

/// The names of the nodes inside the bytes, each once, in file order.
fn names_inside(named: &[(tree_sitter::Node, String)], bytes: ByteRange) -> Vec<String> {
    named
        .iter()
        .filter(|(node, _)| bytes.contains(ByteRange::of(node)))
        .fold(Vec::new(), |mut names, (_, name)| {
            if !names.contains(name) {
                names.push(name.clone());
            }
            names
        })
}
