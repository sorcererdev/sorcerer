#![allow(clippy::too_many_lines)]
mod support;

use std::sync::Arc;

use sorcerer_core::domain::language::Loaded;
use sorcerer_core::domain::unit::{Span, Unit, UnitKind, unit_at, units_of};

fn loaded(name: &str) -> Arc<Loaded> {
    support::languages_with_vendored_grammars()
        .load(name, &support::test_cache())
        .unwrap()
}

fn tuples(us: &[Unit]) -> Vec<(String, UnitKind, u32, u32)> {
    us.iter()
        .map(|u| (u.name.clone(), u.kind.clone(), u.span.start, u.span.end))
        .collect()
}

fn t(name: &str, kind: UnitKind, start: u32, end: u32) -> (String, UnitKind, u32, u32) {
    (name.to_string(), kind, start, end)
}

pub const PY: &str = "import x\n\n@dataclass\nclass Order:\n    id: int\n\n    def cancel(self):\n        return None\n\n    @property\n    def ok(self):\n        return True\n\ndef top():\n    pass\n";

pub const RS: &str = "struct Order { id: u32 }\n\nimpl Order {\n    fn new() -> Self { Order { id: 0 } }\n}\n\nimpl std::fmt::Display for Order {\n    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, \"o\") }\n}\n\nfn main() {}\n";

#[test]
fn python_units_with_decorators_and_methods() {
    use UnitKind::*;
    let us = units_of(&loaded("python"), PY).unwrap();
    assert_eq!(
        tuples(&us),
        vec![
            t("Order", Class, 3, 12),
            t("Order.cancel", Method, 7, 8),
            t("Order.ok", Method, 10, 12),
            t("top", Function, 14, 15)
        ]
    );
}

#[test]
fn rust_units_with_impls_named_by_their_type() {
    use UnitKind::*;
    let us = units_of(&loaded("rust"), RS).unwrap();
    assert_eq!(
        tuples(&us),
        vec![
            t("Order", Class, 1, 1),
            t("Order", Impl, 3, 5),
            t("Order::new", Method, 4, 4),
            t("Order", Impl, 7, 9),
            t("Order::fmt", Method, 8, 8),
            t("main", Function, 11, 11),
        ]
    );
}

#[test]
fn a_decorator_belongs_to_its_def() {
    let us = units_of(&loaded("python"), PY).unwrap();
    assert_eq!(unit_at(&us, 10).unwrap().name, "Order.ok");
}

#[test]
fn nested_names_are_qualified_one_level() {
    let text = "class Outer:\n    class Inner:\n        def m(self):\n            pass\n";
    let us = units_of(&loaded("python"), text).unwrap();
    let names: Vec<_> = us.iter().map(|u| u.name.as_str()).collect();
    assert_eq!(names, vec!["Outer", "Outer.Inner", "Inner.m"]);
}

#[test]
fn unit_at_is_the_innermost() {
    let us = units_of(&loaded("python"), PY).unwrap();
    assert_eq!(unit_at(&us, 8).unwrap().name, "Order.cancel");
    assert_eq!(unit_at(&us, 5).unwrap().name, "Order");
    assert!(unit_at(&us, 1).is_none());
}

#[test]
fn the_body_is_what_textobjects_captures_inside_the_definition() {
    let us = units_of(&loaded("python"), PY).unwrap();
    let top = us.iter().find(|u| u.name == "top").unwrap();
    assert_eq!(top.body, Some(Span { start: 15, end: 15 }));
    // Rust's @function.inner is the items between the braces, not the braces' lines
    let rs =
        "impl A {\n    fn f(&self) {\n        let x = 1;\n        x\n    }\n    fn g() {}\n}\n";
    let us = units_of(&loaded("rust"), rs).unwrap();
    let body = |name: &str| us.iter().find(|u| u.name == name).unwrap().body;
    assert_eq!(body("A::f"), Some(Span { start: 3, end: 4 }));
    assert_eq!(body("A::g"), None);
    assert_eq!(body("A"), Some(Span { start: 2, end: 6 }));
}

#[test]
fn an_unsupported_predicate_names_itself() {
    let l = loaded("python");
    let e = sorcerer_core::domain::query::compile(
        &l.grammar,
        "x.scm",
        "((identifier) @x (#lua-match? @x \"a\"))",
    )
    .unwrap_err();
    assert!(e.to_string().contains("#lua-match?"), "{e}");
    assert!(e.to_string().contains("x.scm"), "{e}");
}

#[test]
fn a_supported_predicate_compiles() {
    let l = loaded("python");
    sorcerer_core::domain::query::compile(
        &l.grammar,
        "x.scm",
        "((identifier) @x (#match? @x \"^a\"))",
    )
    .unwrap();
}

#[test]
fn a_file_that_does_not_parse_still_gives_its_units() {
    let text = "def broken(:\n    return (\n\ndef fine():\n    return 1\n";
    let us = units_of(&loaded("python"), text).unwrap();
    assert!(us.iter().any(|u| u.name == "fine"), "{:?}", tuples(&us));
}

#[test]
fn a_project_query_that_does_not_compile_is_an_error_naming_its_file() {
    let d = support::git_project();
    support::write(
        d.path(),
        ".sorcerer/languages/python/queries/tags.scm",
        "(not_a_node) @x\n",
    );
    let mut ls = sorcerer_core::domain::project::Project::open(d.path())
        .unwrap()
        .languages;
    ls.override_grammar(
        "python",
        sorcerer_core::domain::language::GrammarSource::Local(support::vendored("python")),
    );
    let e = ls
        .load("python", &support::test_cache())
        .unwrap_err()
        .to_string();
    assert!(e.contains("tags.scm"), "{e}");
}

const RS_BROKEN: &str = "struct Cart;\n\nimpl Cart {\n    fn before(&self) {}\n\n    pub fn handle(&self) -> u32 {\n        look the table up\n        if the party is too big say so\n    }\n}\n\nfn after() {}\n";

#[test]
fn a_line_the_parser_lost_gets_the_error_region_around_it() {
    use sorcerer_core::domain::broken_region::unit_or_broken_region_at;
    let lang = loaded("rust");
    let units = units_of(&lang, RS_BROKEN).unwrap();
    let region = unit_or_broken_region_at(&lang, RS_BROKEN, &units, 8)
        .unwrap()
        .expect("a region around the cursor line");
    assert_eq!(region.kind, UnitKind::BrokenRegion);
    assert!(region.span.holds(8), "{:?}", region.span);
    assert_eq!(region.span, Span { start: 7, end: 10 });
    assert!(region.fingerprint.as_str().len() == 7);
}

#[test]
fn a_clean_file_has_no_broken_region_and_keeps_unit_at() {
    use sorcerer_core::domain::broken_region::{broken_region_at, unit_or_broken_region_at};
    let lang = loaded("rust");
    let units = units_of(&lang, RS).unwrap();
    assert!(broken_region_at(&lang, RS, 4).unwrap().is_none());
    let found = unit_or_broken_region_at(&lang, RS, &units, 4)
        .unwrap()
        .unwrap();
    assert_eq!(found.name, "Order::new");
    assert!(
        unit_or_broken_region_at(&lang, RS, &units, 2)
            .unwrap()
            .is_none()
    );
}

/// Each unit as (name, span, definition lines).
fn spans(us: &[Unit]) -> Vec<(String, Span, Span)> {
    us.iter()
        .map(|u| (u.name.clone(), u.span, u.definition))
        .collect()
}

fn lines(start: u32, end: u32) -> Span {
    Span { start, end }
}

const HS: &str = "module A where\n\nimport B\n\n-- | Closes a table.\ncloseTable :: Int -> Int\n-- a stray comment\ncloseTable 0 = 0\ncloseTable n = n + 1\n\nlone :: Int\n\n-- | Opens one.\nopenTable :: Int -> Int\n{-# INLINE openTable #-}\nopenTable n = n\n";

#[test]
fn a_haskell_function_takes_in_its_signature_and_haddock_on_its_first_equation() {
    let us = units_of(&loaded("haskell"), HS).unwrap();
    assert_eq!(
        spans(&us),
        vec![
            // the haddock is the last child of the imports, the signature the first declaration
            ("closeTable".into(), lines(5, 8), lines(8, 8)),
            // a second equation is a unit of its own, not widened
            ("closeTable".into(), lines(9, 9), lines(9, 9)),
            // a pragma between the signature and the equation is part of the whole; the
            // signature with no equation (`lone`) is no unit
            ("openTable".into(), lines(13, 16), lines(16, 16)),
        ]
    );
}

#[test]
fn an_elm_function_takes_in_its_doc_comment_and_annotation() {
    let elm = "module A exposing (..)\n\nimport B\n\n\n{-| Closes a table.\n-}\ncloseTable : Int -> Int\n-- why\ncloseTable n =\n    n + 1\n\n\n{- not a doc -}\nopenTable : Int -> Int\nopenTable n =\n    n\n";
    let us = units_of(&loaded("elm"), elm).unwrap();
    assert_eq!(
        spans(&us),
        vec![
            ("closeTable".into(), lines(6, 11), lines(10, 11)),
            // an ordinary block comment is not a doc comment: the whole starts at the annotation
            ("openTable".into(), lines(15, 17), lines(16, 17)),
        ]
    );
}

#[test]
fn a_decorated_python_unit_is_defined_on_its_def_line() {
    let us = units_of(&loaded("python"), PY).unwrap();
    let ok = us.iter().find(|u| u.name == "Order.ok").unwrap();
    assert_eq!((ok.span, ok.definition), (lines(10, 12), lines(11, 12)));
    let order = us.iter().find(|u| u.name == "Order").unwrap();
    assert_eq!((order.span, order.definition), (lines(3, 12), lines(4, 12)));
}

/// Python, with the project's own `textobjects.scm` in place of the shipped one.
fn python_with_textobjects(textobjects: &str) -> Arc<Loaded> {
    let d = support::git_project();
    support::write(
        d.path(),
        ".sorcerer/languages/python/queries/textobjects.scm",
        textobjects,
    );
    let mut ls = sorcerer_core::domain::project::Project::open(d.path())
        .unwrap()
        .languages;
    ls.override_grammar(
        "python",
        sorcerer_core::domain::language::GrammarSource::Local(support::vendored("python")),
    );
    ls.load("python", &support::test_cache()).unwrap()
}

#[test]
fn an_outer_run_that_would_take_in_the_unit_before_is_not_chosen() {
    // two functions side by side, captured as one outer run: it holds `b` and ends where `b`
    // ends, but it also holds `a`, which `b` does not, so neither unit widens over the other
    let python = python_with_textobjects(
        "((function_definition) @function.outer . (function_definition) @function.outer)\n",
    );
    let text = "def a():\n    pass\n\ndef b():\n    pass\n";
    let us = units_of(&python, text).unwrap();
    assert_eq!(
        spans(&us),
        vec![
            ("a".into(), lines(1, 2), lines(1, 2)),
            ("b".into(), lines(4, 5), lines(4, 5)),
        ]
    );
}

#[test]
fn an_outer_run_of_a_comment_and_a_definition_widens_the_unit_over_the_comment() {
    let python = python_with_textobjects(
        "((comment) @function.outer . (function_definition) @function.outer)\n",
    );
    let text = "x = 1\n# Says hello.\ndef hello():\n    pass\n";
    let us = units_of(&python, text).unwrap();
    assert_eq!(spans(&us), vec![("hello".into(), lines(2, 4), lines(3, 4))]);
}

const DART: &str = "/// Closes a table.\n@deprecated\nFuture<int> closeTable(\n  int n,\n) async {\n  void local() {}\n  return n;\n}\n\nclass Order {\n  int abstractOne();\n\n  /// The total.\n  int get total => 1;\n}\n";

#[test]
fn a_dart_function_is_its_signature_and_body_widened_over_its_doc_and_annotation() {
    let us = units_of(&loaded("dart"), DART).unwrap();
    assert_eq!(
        spans(&us),
        vec![
            // the definition is the signature (lines 3-5) and the body (5-8) side by side
            ("closeTable".into(), lines(1, 8), lines(3, 8)),
            ("Order".into(), lines(10, 15), lines(10, 15)),
            // a method with no body is no unit; a getter keeps its class's name
            ("Order.total".into(), lines(13, 14), lines(14, 14)),
        ]
    );
    // the local function's body is a smaller definition, not the unit's own body
    let close_table = &us[0];
    assert_eq!(close_table.body, Some(lines(6, 7)));
}

#[test]
fn a_doc_comment_on_the_line_the_unit_before_ends_on_does_not_widen() {
    // the haddock sits at the end of `x`'s line: taking it in would put `f` on `x`'s line and
    // make `x` a part of `f`
    let hs = "module A where\n\nx = 1 -- ^ doc\nf :: Int\nf = 2\n";
    assert_eq!(
        spans(&units_of(&loaded("haskell"), hs).unwrap()),
        vec![
            ("x".into(), lines(3, 3), lines(3, 3)),
            ("f".into(), lines(4, 5), lines(5, 5)),
        ]
    );
    let dart = "int a() => 1; /// b\nint b() => 2;\n";
    assert_eq!(
        spans(&units_of(&loaded("dart"), dart).unwrap()),
        vec![
            ("a".into(), lines(1, 1), lines(1, 1)),
            ("b".into(), lines(2, 2), lines(2, 2)),
        ]
    );
    // without the rule, `x` (6-7) and `f` (7-10) would cross
    let elm = "module A exposing (..)\n\nimport B\n\n\nx =\n    1 {-| d -}\nf : Int\nf =\n    2\n";
    assert_eq!(
        spans(&units_of(&loaded("elm"), elm).unwrap()),
        vec![
            ("x".into(), lines(6, 7), lines(6, 7)),
            ("f".into(), lines(8, 10), lines(9, 10)),
        ]
    );
}

#[test]
fn an_elm_modules_doc_comment_is_not_its_first_declarations() {
    let elm = "module A exposing (f, T)\n\n{-| Module doc.\n-}\n\nf : Int\nf =\n    1\n";
    assert_eq!(
        spans(&units_of(&loaded("elm"), elm).unwrap()),
        vec![("f".into(), lines(6, 8), lines(7, 8))]
    );
    let typed = "module A exposing (T)\n\n{-| Module doc.\n-}\n\ntype alias T =\n    Int\n";
    assert_eq!(
        spans(&units_of(&loaded("elm"), typed).unwrap()),
        vec![("T".into(), lines(6, 7), lines(6, 7))]
    );
}
