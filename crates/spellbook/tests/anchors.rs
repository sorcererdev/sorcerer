//! Anchor phrases over Python and Rust files shaped like bistro's commands and their tests.
//! Every phrase resolves through the language's query captures, so the same words work in both.

mod support;

use std::path::Path;

use spellbook::adapters::query_anchors::QueryAnchors;
use spellbook::domain::anchor::{Anchor, Place, Resolution};
use spellbook::ports::anchors::Anchors;
use support::*;

const CLOSE_TABLE: &str = r#""""Close a table for the night."""

from dataclasses import dataclass
import sqlite3

from bistro.shared.result import Ok


class CloseTable:
    def __init__(self) -> None:
        """Takes the ports it uses; main.py passes their adapters."""

    def handle(self, input: str) -> None:
        conn = sqlite3.connect(input)
        return conn
"#;

const CLOSE_TABLE_TEST: &str = r#"from bistro.booking.commands.close_table import CloseTable
from bistro.shared.result import Ok


def command() -> CloseTable:
    return CloseTable()


def query() -> CloseTable:
    return CloseTable(
        bookings=InMemoryBookingRepository(),
        tables=tables,
    )
"#;

const ONE_PER_LINE: &str = r#"class CreateBooking:
    def __init__(
        self,
        bookings: BookingRepository,
        tables: TableRepository
    ) -> None:
        self.bookings = bookings
"#;

fn resolve(text: &str, phrase: &str) -> Resolution {
    resolve_in("src/bistro/booking/commands/close_table.py", text, phrase)
}

fn resolve_rust(text: &str, phrase: &str) -> Resolution {
    resolve_in("src/booking/commands/cancel_booking.rs", text, phrase)
}

fn resolve_in(file: &str, text: &str, phrase: &str) -> Resolution {
    let dir = bistro_project();
    let wired = wired_at(dir.path());
    let anchors = QueryAnchors::new(&wired.grammars);
    anchors
        .resolve(Path::new(file), text, &Anchor::parse(phrase).unwrap())
        .unwrap()
}

fn resolve_inserting(file: &str, text: &str, phrase: &str, inserting: &str) -> Resolution {
    let dir = bistro_project();
    let wired = wired_at(dir.path());
    let anchors = QueryAnchors::new(&wired.grammars);
    anchors
        .resolve_inserting(
            Path::new(file),
            text,
            &Anchor::parse(phrase).unwrap(),
            inserting,
        )
        .unwrap()
}

fn lines(row: usize, indent: &str, suffix: &str) -> Resolution {
    Resolution::At(Place::Lines {
        row,
        indent: indent.into(),
        suffix: suffix.into(),
    })
}

fn in_line(row: usize, column: usize, prefix: &str) -> Resolution {
    in_line_with(row, column, prefix, "")
}

fn in_line_with(row: usize, column: usize, prefix: &str, suffix: &str) -> Resolution {
    Resolution::At(Place::InLine {
        row,
        column,
        prefix: prefix.into(),
        suffix: suffix.into(),
    })
}

#[test]
fn end_of_imports_keeps_an_ordered_last_block_in_order() {
    let python = "src/bistro/booking/commands/close_table.py";
    let port = "from bistro.booking.ports.table_repository import TableRepository\n";
    // the last block (row 5) is one import, in order, and the port's sorts before it
    assert_eq!(
        resolve_inserting(python, CLOSE_TABLE, "end of imports", port),
        lines(5, "", "")
    );
    // a text sorting after the whole block goes at the end, as without it
    assert_eq!(
        resolve_inserting(python, CLOSE_TABLE, "end of imports", "from zoo import Z\n"),
        lines(6, "", "")
    );
    // a block out of order is left as it is: the end
    let unordered = "from b import B\nfrom a import A\n\nX = 1\n";
    assert_eq!(
        resolve_inserting(python, unordered, "end of imports", "from aa import C\n"),
        lines(2, "", "")
    );
    let rust = "use std::rc::Rc;\n\nuse crate::a::A;\nuse crate::c::C;\n\nfn f() {}\n";
    assert_eq!(
        resolve_inserting(
            "src/booking/commands/cancel_booking.rs",
            rust,
            "end of imports",
            "use crate::b::B;\n"
        ),
        lines(3, "", "")
    );
    // start of imports does not look at the text
    assert_eq!(
        resolve_inserting(
            python,
            CLOSE_TABLE,
            "start of imports",
            "from zoo import Z\n"
        ),
        lines(2, "", "")
    );
}

#[test]
fn end_of_imports_is_after_the_last_top_level_import() {
    assert_eq!(resolve(CLOSE_TABLE, "end of imports"), lines(6, "", ""));
    assert_eq!(resolve(CLOSE_TABLE, "start of imports"), lines(2, "", ""));
    assert_eq!(
        resolve(CLOSE_TABLE_TEST, "end of imports"),
        lines(2, "", "")
    );
    assert_eq!(
        resolve("\"\"\"A module.\"\"\"\n\nX = 1\n", "end of imports"),
        lines(1, "", "")
    );
}

#[test]
fn a_method_body_ends_after_its_last_statement() {
    assert_eq!(
        resolve(CLOSE_TABLE, "end of function CloseTable.__init__"),
        lines(11, "        ", "")
    );
    assert_eq!(
        resolve(CLOSE_TABLE, "end of function handle"),
        lines(15, "        ", "")
    );
    assert_eq!(
        resolve(CLOSE_TABLE, "end of class CloseTable"),
        lines(15, "    ", "")
    );
    assert_eq!(
        resolve(CLOSE_TABLE, "end of function Nope.__init__"),
        Resolution::Missing {
            what: "function `Nope.__init__`".into()
        }
    );
}

#[test]
fn a_one_line_parameter_list_takes_the_new_one_on_its_line() {
    // `    def __init__(self) -> None:`: `self` ends at column 21.
    assert_eq!(
        resolve(CLOSE_TABLE, "end of parameters in CloseTable.__init__"),
        in_line(9, 21, ", ")
    );
}

#[test]
fn a_one_per_line_parameter_list_takes_a_line_of_its_own() {
    // No separator after the last item: the separator and a new line join its line.
    assert_eq!(
        resolve(ONE_PER_LINE, "end of parameters in CreateBooking.__init__"),
        in_line(4, 31, ",\n        ")
    );
    let with_comma = ONE_PER_LINE.replace("TableRepository\n", "TableRepository,\n");
    assert_eq!(
        resolve(&with_comma, "end of parameters in CreateBooking.__init__"),
        lines(5, "        ", ",")
    );
}

#[test]
fn calls_resolve_by_name_and_narrow_with_in() {
    assert_eq!(
        resolve(CLOSE_TABLE_TEST, "end of call CloseTable in command"),
        in_line(5, 22, "")
    );
    assert_eq!(
        resolve(CLOSE_TABLE_TEST, "end of call CloseTable in query"),
        lines(12, "        ", ",")
    );
    assert_eq!(
        resolve(CLOSE_TABLE_TEST, "end of call CloseTable"),
        Resolution::Several {
            what: "call `CloseTable`".into(),
            count: 2
        }
    );
}

#[test]
fn a_call_owns_the_argument_list_anywhere_inside_it_even_before_a_trailing_lambda() {
    let kotlin = "fun f() {\n    repo.save(a, b)\n    k(1) { g(3) }\n    h { it }\n}\n";
    let at = |phrase: &str| resolve_in("src/Calls.kt", kotlin, phrase);
    assert_eq!(at("end of call repo.save"), in_line(1, 18, ", "));
    assert_eq!(at("end of call save"), in_line(1, 18, ", "));
    assert_eq!(at("end of call k"), in_line(2, 7, ", "));
    assert_eq!(at("end of call g"), in_line(2, 14, ", "));
    assert_eq!(
        at("end of call h"),
        Resolution::Refused {
            why: "call `h` has no argument list".into()
        }
    );
}

#[test]
fn a_dart_call_is_found_by_its_callee_as_written_or_its_name() {
    let dart = "void f() {\n  repo.save(a, b);\n  a.b(1).c(2);\n}\n";
    let at = |phrase: &str| resolve_in("lib/calls.dart", dart, phrase);
    assert_eq!(at("end of call repo.save"), in_line(1, 16, ", "));
    assert_eq!(at("end of call save"), in_line(1, 16, ", "));
    assert_eq!(at("end of call a.b(1).c"), in_line(2, 12, ", "));
    assert_eq!(at("end of call c"), in_line(2, 12, ", "));
    assert_eq!(at("end of call b"), in_line(2, 7, ", "));
}

#[test]
fn a_dart_call_over_several_lines_is_found_by_its_callee_on_one() {
    let dart = "void f() {\n  repo\n      // keep it\n      .save(a, b);\n}\n";
    let at = |phrase: &str| resolve_in("lib/calls.dart", dart, phrase);
    assert_eq!(at("end of call repo.save"), in_line(3, 16, ", "));
}

#[test]
fn a_comment_in_a_body_or_a_list_is_not_an_item() {
    let text = "class A:\n    def f(self, a):\n        x = 1\n        # the end\n";
    assert_eq!(
        resolve(text, "end of function A.f"),
        lines(3, "        ", "")
    );
    let one = "class A:\n    def f(\n        self,  # me\n    ) -> None:\n        pass\n";
    assert_eq!(
        resolve(one, "end of parameters in A.f"),
        lines(3, "        ", ",")
    );
}

#[test]
fn a_list_of_one_takes_the_languages_separator() {
    // `[syntax] list_separator` in language.toml: nothing between items to read it from.
    assert_eq!(
        resolve(CLOSE_TABLE, "start of parameters in CloseTable.__init__"),
        in_line_with(9, 17, "", ", ")
    );
    assert_eq!(
        resolve(
            "def command():\n    return CloseTable()\n",
            "end of call CloseTable in command"
        ),
        in_line(1, 22, "")
    );
}

#[test]
fn a_module_docstring_and_leading_comments_come_before_the_first_import() {
    let text = "# a header\n\"\"\"The module.\"\"\"\n\nX = 1\n";
    assert_eq!(resolve(text, "end of imports"), lines(2, "", ""));
    let rust = "//! The module.\n//! More.\n\npub struct A;\n";
    assert_eq!(resolve_rust(rust, "end of imports"), lines(2, "", ""));
}

const CANCEL_BOOKING: &str = r#"//! Cancel a booking.

use std::rc::Rc;

use crate::booking::ports::id_generator::IdGenerator;

pub struct CancelBooking {
    ids: Rc<dyn IdGenerator>,
}

impl CancelBooking {
    pub fn new<T: Into<String>>(ids: Rc<dyn IdGenerator>) -> CancelBooking {
        CancelBooking { ids }
    }

    pub fn handle(&self, id: &str) -> Result<(), String> {
        // nothing yet
        todo!("hole handle: cancel it")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::booking::ports::id_generator::in_memory::SequentialIds;

    fn command() -> CancelBooking {
        CancelBooking::new(Rc::new(SequentialIds::default()))
    }
}
"#;

#[test]
fn rust_imports_end_after_the_last_top_level_use() {
    // the `use` lines inside `mod tests` are the module's, not the file's
    assert_eq!(
        resolve_rust(CANCEL_BOOKING, "end of imports"),
        lines(5, "", "")
    );
    assert_eq!(
        resolve_rust(CANCEL_BOOKING, "start of imports"),
        lines(2, "", "")
    );
}

#[test]
fn rust_bodies_are_the_textobjects_inner_items() {
    assert_eq!(
        resolve_rust(CANCEL_BOOKING, "end of class CancelBooking"),
        lines(8, "    ", "")
    );
    assert_eq!(
        resolve_rust(CANCEL_BOOKING, "end of function CancelBooking::handle"),
        lines(18, "        ", "")
    );
    assert_eq!(
        resolve_rust(CANCEL_BOOKING, "start of function CancelBooking::handle"),
        lines(17, "        ", "")
    );
}

#[test]
fn rust_parameters_are_the_functions_own_list_not_its_generics() {
    // `ids: Rc<dyn IdGenerator>` ends at column 56 of row 11, after `<T: Into<String>>`
    assert_eq!(
        resolve_rust(CANCEL_BOOKING, "end of parameters in CancelBooking::new"),
        in_line(11, 56, ", ")
    );
}

#[test]
fn rust_calls_include_a_path_call_and_a_struct_literal() {
    // `CancelBooking::new(Rc::new(SequentialIds::default()))`: after the last argument
    assert_eq!(
        resolve_rust(CANCEL_BOOKING, "end of call CancelBooking::new in command"),
        in_line(27, 60, ", ")
    );
    // the struct literal `CancelBooking { ids }` builds it: after `ids`
    assert_eq!(
        resolve_rust(
            CANCEL_BOOKING,
            "end of call CancelBooking in CancelBooking::new"
        ),
        in_line(12, 27, ", ")
    );
}

#[test]
fn before_a_decorated_function_is_above_its_decorators_and_after_it_is_below_it() {
    let text = "class Order:\n    @property\n    @cached\n    def ok(self):\n        return True\n\ndef top():\n    pass\n";
    // never between a decorator and its `def`
    assert_eq!(
        resolve(text, "before function Order.ok"),
        lines(1, "    ", "")
    );
    assert_eq!(
        resolve(text, "after function Order.ok"),
        lines(5, "    ", "")
    );
    assert_eq!(resolve(text, "before function top"), lines(6, "", ""));
    assert_eq!(
        resolve(text, "end of function Order.ok"),
        lines(5, "        ", "")
    );
}

#[test]
fn before_a_function_with_a_signature_is_above_its_doc_and_signature() {
    let text = "module A where\n\n-- | Closes a table.\ncloseTable :: Int -> Int\ncloseTable n = n + 1\n\nopenTable :: Int -> Int\nopenTable n = n\n";
    let resolve_haskell = |phrase: &str| resolve_in("src/A.hs", text, phrase);
    assert_eq!(
        resolve_haskell("before function closeTable"),
        lines(2, "", "")
    );
    assert_eq!(
        resolve_haskell("after function closeTable"),
        lines(5, "", "")
    );
    assert_eq!(
        resolve_haskell("before function openTable"),
        lines(6, "", "")
    );
}

#[test]
fn a_unit_of_a_signature_and_a_body_has_its_parameters_and_lands_before_its_doc() {
    let text = "/// Closes a table.\n@deprecated\nint closeTable(\n  int table,\n  int night,\n) {\n  return table;\n}\n\nint one(int a) => a;\n";
    let resolve_dart = |phrase: &str| resolve_in("lib/close_table.dart", text, phrase);
    assert_eq!(resolve_dart("before function closeTable"), lines(0, "", ""));
    assert_eq!(resolve_dart("after function closeTable"), lines(8, "", ""));
    assert_eq!(
        resolve_dart("end of parameters in closeTable"),
        lines(5, "  ", ",")
    );
    assert_eq!(
        resolve_dart("end of parameters in one"),
        in_line(9, 13, ", ")
    );
    assert_eq!(
        resolve_dart("end of function closeTable"),
        lines(7, "  ", "")
    );
}

#[test]
fn a_preamble_line_comes_before_the_first_import_too() {
    // `@preamble` marks a file's heading line (a package or namespace line); here a Rust inner
    // attribute stands in for one, through a project query file
    let text = "//! The module.\n#![allow(dead_code)]\n\npub struct A;\n";
    let resolve_with = |preamble: Option<&str>| {
        let dir = bistro_project();
        if let Some(query) = preamble {
            write_file(
                dir.path(),
                ".sorcerer/languages/rust/queries/preamble.scm",
                query,
            );
        }
        let wired = wired_at(dir.path());
        QueryAnchors::new(&wired.grammars)
            .resolve(
                Path::new("src/booking/a.rs"),
                text,
                &Anchor::parse("end of imports").unwrap(),
            )
            .unwrap()
    };
    assert_eq!(resolve_with(None), lines(1, "", ""));
    assert_eq!(
        resolve_with(Some("(inner_attribute_item) @preamble\n")),
        lines(2, "", "")
    );
}
