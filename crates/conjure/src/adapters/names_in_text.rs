//! The calls and definitions in a text, by the language's queries: what a rules retry is
//! compared on. No language is named here; a language whose queries capture no
//! `@reference.call` simply has no calls.

use sorcerer_core::domain::captures::{ARGUMENTS, Call, Captures};
use sorcerer_core::domain::language::Loaded;
use sorcerer_core::domain::unit::units_of;
use tree_sitter::Node;

use crate::domain::retry_drops::{NameKind, NamedInText};

/// Every call and definition in the text, in file order; none when the parser gives up.
///
/// A call is named by its callee as written, its argument lists shortened to their brackets
/// and its spaces squeezed: `std::fs::write("a", b)` is `std::fs::write`, and
/// `db.connect("x").total()` is `db.connect().total`. A call with no `@arguments` (a macro)
/// is named up to its `@name`. A definition is named as its unit is (`Order.cancel`).
pub fn names_in(lang: &Loaded, text: &str) -> Vec<NamedInText> {
    let Ok(Some(tree)) = lang.parse(text) else {
        return Vec::new();
    };
    let captures = Captures::of(lang, &tree, text);
    let argument_lists = captures.nodes(&[ARGUMENTS]);
    let calls = captures.calls(text).into_iter().filter_map(|call| {
        let start = call.run.first().start_position();
        Some(NamedInText {
            kind: NameKind::Call,
            name: callee_of(&call, &captures, &argument_lists, text)?,
            line: start.row as u32 + 1,
            column: start.column as u32,
        })
    });
    let definitions = units_of(lang, text)
        .unwrap_or_default()
        .into_iter()
        .map(|unit| NamedInText {
            kind: NameKind::Definition,
            name: unit.name,
            line: unit.definition.start,
            column: 0,
        });
    let mut found: Vec<NamedInText> = calls.chain(definitions).collect();
    found.sort_by_key(|named| (named.line, named.column));
    found
}

/// The call's text before its own argument list (or up to its name, when it has none), with
/// every argument list inside it cut to its brackets and its spaces squeezed. A call whose
/// text before its list is empty (the list is where the call starts) is named by its `@name`.
fn callee_of(
    call: &Call,
    captures: &Captures,
    argument_lists: &[Node],
    text: &str,
) -> Option<String> {
    let (start, name) = (call.run.bytes().start, call.name.as_str());
    let end = match captures.arguments_of(call) {
        Some(list) if text[start..list.start_byte()].trim().is_empty() => {
            return Some(name.split_whitespace().collect::<String>()).filter(|n| !n.is_empty());
        }
        Some(list) => list.start_byte(),
        None => start + text[start..call.run.bytes().end].find(name)? + name.len(),
    };
    let inner_lists: Vec<&Node> = argument_lists
        .iter()
        .filter(|list| list.start_byte() >= start && list.end_byte() <= end)
        .collect();
    let mut callee = String::new();
    let mut at = start;
    for list in inner_lists {
        if list.start_byte() < at {
            continue;
        }
        callee.push_str(&text[at..list.start_byte()]);
        callee.push_str(&brackets_of(&text[list.byte_range()]));
        at = list.end_byte();
    }
    callee.push_str(&text[at..end]);
    let squeezed: String = callee.split_whitespace().collect();
    (!squeezed.is_empty()).then_some(squeezed)
}

/// An argument list's opening and closing characters: `("a", b)` is `()`.
fn brackets_of(list: &str) -> String {
    let mut chars = list.chars();
    match (chars.next(), chars.next_back()) {
        (Some(open), Some(close)) => format!("{open}{close}"),
        _ => String::new(),
    }
}
