//! `start of class X` in the JVM languages: for a class with members it lands before the first
//! member, never on the class's header row. A data class, a case class and a record with no
//! members count their name as the body (so they are never stubs), and that must not move the
//! start of a class that has members.

mod support;

use std::path::Path;

use spellbook::adapters::query_anchors::QueryAnchors;
use spellbook::domain::anchor::{Anchor, Place, Resolution};
use spellbook::ports::anchors::Anchors;
use support::*;

/// The row `phrase` resolves to in `text`, written as the file `file`.
fn row_of(file: &str, text: &str, phrase: &str) -> usize {
    let dir = bistro_project();
    let wired = wired_at(dir.path());
    let anchors = QueryAnchors::new(&wired.grammars);
    match anchors
        .resolve(Path::new(file), text, &Anchor::parse(phrase).unwrap())
        .unwrap()
    {
        Resolution::At(Place::Lines { row, .. }) => row,
        other => panic!("`{phrase}` in {file}: {other:?}"),
    }
}

#[test]
fn the_start_of_a_class_with_members_is_before_its_first_member() {
    let kotlin = "data class Counted(val n: Int) {\n    fun twice(): Int = n * 2\n}\n\n\
                  class Holder(val a: Int) {\n    fun again(): Int = a\n}\n";
    assert_eq!(row_of("A.kt", kotlin, "start of class Counted"), 1);
    assert_eq!(row_of("A.kt", kotlin, "start of class Holder"), 5);

    let scala = "case class Counted(n: Int) {\n  def twice(): Int = n * 2\n}\n\n\
                 class Holder(a: Int) {\n  def again(): Int = a\n}\n";
    assert_eq!(row_of("A.scala", scala, "start of class Counted"), 1);
    assert_eq!(row_of("A.scala", scala, "start of class Holder"), 5);

    let java = "record Counted(int n) {\n    int twice() { return n * 2; }\n}\n";
    let class = "class Counted {\n    int twice() { return 2; }\n}\n";
    assert_eq!(
        row_of("A.java", java, "start of class Counted"),
        row_of("A.java", class, "start of class Counted"),
    );
}
