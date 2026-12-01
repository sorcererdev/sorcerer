//! Values inside a hole tag: a hole's name and instruction may hold a template body's values,
//! filters, `if` and `for`, filled before the hole is read. A template an `each` edit writes
//! names each hole after its item; any template may build an instruction from the model.
//!
//! ```text
//! {= ? refuse_{= item|snake =}: block | set up a saved {= root.name =} for which {= item.name =} refuses with{= for v in item.error_variants =} {= v.name =}{= end =} =}
//! ```
//!
//! Over Workout's `log_set` that is the hole `refuse_log_set` with the instruction `set up a saved
//! Workout for which log_set refuses with NoSuchEntry BadReps`. `[holes.X]` names such a hole as
//! written: `[holes."refuse_{= item|snake =}"]`. Inside a hole tag a bare `item` (with or without
//! filters) is the item's name, as in a path, so a hole is named the way its file is;
//! `item.error_variants` and the other parts read the record as anywhere in the body.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;
use sorcerer_core::domain::template_blocks::{Bindings, Expanded, expand, parse_body};

use crate::domain::inputs::ITEM;

/// What a hole's instruction may not hold, as a sentence says it: a placeholder puts the
/// instruction inside a string or a comment (a Rust format string, a shell's `"…"`, a C
/// comment, an HTML comment).
pub const NOT_IN_AN_INSTRUCTION: &str =
    "no quote, backslash, brace, new line, $, backtick, */ or -->";

/// Whether an instruction is plain: none of what [`NOT_IN_AN_INSTRUCTION`] names, and no
/// template tag.
pub fn is_plain_instruction(instruction: &str) -> bool {
    let refused = ['"', '\\', '\n', '\r', '{', '}', '$', '`'];
    !instruction.contains(refused)
        && !["*/", "-->", "{="]
            .iter()
            .any(|marker| instruction.contains(marker))
}

/// What a hole's name may hold once filled: letters, digits, `_` and `-`.
fn is_a_hole_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// What stands in for each value in a hole tag while the template is checked at load.
const STAND_IN: &str = "x";

/// A template whose hole tags' values are filled, and each filled hole name's name as written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HolesFilled {
    pub text: String,
    written: BTreeMap<String, String>,
}

impl HolesFilled {
    /// The name a hole was written with in the template (what `[holes.X]` keys on); the name
    /// itself when it held no values.
    pub fn written_name<'n>(&'n self, name: &'n str) -> &'n str {
        self.written.get(name).map_or(name, String::as_str)
    }
}

/// The template with every value in a hole tag filled from the bindings (as a body fills its
/// own), and each filled name kept with its written one. A hole inside a hole stops.
///
/// Example: `{= ? refuse_{= item|snake =}: block | … =}` with `item` the method `log_set` is
/// `{= ? refuse_log_set: block | … =}`, its written name `refuse_{= item|snake =}`.
pub fn holes_filled(template: &str, bindings: &Bindings) -> Result<HolesFilled, String> {
    let filled = tags_rewritten(template, &|inside| {
        let inside = item_named(inside);
        let nodes = parse_body(&inside)?;
        expand(&nodes, bindings, &inside)?
            .into_iter()
            .map(|part| match part {
                Expanded::Text(text) => Ok(text),
                Expanded::Hole { name, .. } => Err(hole_in_a_hole_text(name)),
            })
            .collect()
    })?;
    match filled.written.keys().find(|name| !is_a_hole_name(name)) {
        Some(name) => Err(not_a_hole_name_text(name)),
        None => Ok(filled),
    }
}

/// "the hole name refuse_Result<(), WorkoutError> is not a name: …".
fn not_a_hole_name_text(name: &str) -> String {
    format!(
        "the hole name {name} is not a name: once filled, a hole's name is letters, digits, _ and -"
    )
}

/// The template as the load checks read it: every value in a hole tag replaced by `x`, the
/// insides that held values (each checked as a body of its own), and each stood-in name's
/// written name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HolesStoodIn {
    pub text: String,
    /// Each hole tag's inside, after its `?`, that holds values, in template order.
    pub insides: Vec<String>,
    written: BTreeMap<String, String>,
}

impl HolesStoodIn {
    /// The name a hole was written with; the name itself when it held no values.
    pub fn written_name<'n>(&'n self, name: &'n str) -> &'n str {
        self.written.get(name).map_or(name, String::as_str)
    }

    /// The written names that hold values (`refuse_{= item|snake =}`).
    pub fn names_with_values(&self) -> impl Iterator<Item = &str> {
        self.written
            .values()
            .map(String::as_str)
            .filter(|name| name.contains("{="))
    }
}

/// The template with each value in a hole tag standing in as `x` (see [`HolesStoodIn`]).
pub fn holes_stood_in(template: &str) -> Result<HolesStoodIn, String> {
    let mut insides = Vec::new();
    let filled = tags_rewritten(template, &|inside| {
        Ok(nested_tags(inside)
            .into_iter()
            .rev()
            .fold(inside.to_string(), |text, tag| {
                format!("{}{STAND_IN}{}", &text[..tag.start], &text[tag.end..])
            }))
    })?;
    let mut rest = template;
    while let Some((range, inside)) = next_hole_tag(rest) {
        if inside.contains("{=") {
            insides.push(item_named(inside));
        }
        rest = &rest[range.end..];
    }
    Ok(HolesStoodIn {
        text: filled.text,
        insides,
        written: filled.written,
    })
}

/// A hole tag's inside with each bare `item` value (`{= item =}`, `{= item|snake =}`) reading
/// the item's `name`.
fn item_named(inside: &str) -> String {
    BARE_ITEM
        .replace_all(inside, format!("{{= {ITEM}.name $1"))
        .into_owned()
}

/// A value that is `item` alone, before its filters or its tag's end.
static BARE_ITEM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"\{{=\s*{ITEM}\s*(\||=\}})")).expect("regex"));

/// The template with each hole tag that holds values rewritten by `rewrite` (given the tag's
/// inside after its `?`), each new name kept with its written one.
fn tags_rewritten(
    template: &str,
    rewrite: &dyn Fn(&str) -> Result<String, String>,
) -> Result<HolesFilled, String> {
    let mut text = String::new();
    let mut written = BTreeMap::new();
    let mut rest = template;
    while let Some((range, inside)) = next_hole_tag(rest) {
        text.push_str(&rest[..range.start]);
        match inside.contains("{=") {
            true => {
                let new_inside = rewrite(inside)?;
                written.insert(name_in(&new_inside), name_in(inside));
                text.push_str(&format!("{{= ?{new_inside}=}}"));
            }
            false => text.push_str(&rest[range.clone()]),
        }
        rest = &rest[range.end..];
    }
    text.push_str(rest);
    Ok(HolesFilled { text, written })
}

/// The next hole tag in the text: its range, from `{=` to its own `=}`, and its inside after
/// the `?`. A tag that is not a hole is passed over; an unclosed one ends the search.
fn next_hole_tag(text: &str) -> Option<(Range<usize>, &str)> {
    let mut from = 0;
    while let Some(open) = text[from..].find("{=").map(|at| from + at) {
        let end = open + tag_end(&text[open..])?;
        let inside = &text[open + 2..end - 2];
        if let Some(after) = inside.trim_start().strip_prefix('?') {
            return Some((open..end, after));
        }
        from = end;
    }
    None
}

/// The length of the tag at the start of the text, up to and including its own `=}`, counting
/// the tags nested in it; `None` when it is never closed.
fn tag_end(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut at = 0;
    while at + 1 < bytes.len() {
        match &bytes[at..at + 2] {
            b"{=" => {
                depth += 1;
                at += 2;
            }
            b"=}" => {
                depth -= 1;
                at += 2;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => at += 1,
        }
    }
    None
}

/// The ranges of the tags inside a hole tag's inside, outermost only.
fn nested_tags(inside: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(open) = inside[from..].find("{=").map(|at| from + at) {
        let Some(length) = tag_end(&inside[open..]) else {
            break;
        };
        found.push(open..open + length);
        from = open + length;
    }
    found
}

/// A hole's name: its inside up to the first `:` outside a nested tag, trimmed.
fn name_in(inside: &str) -> String {
    let nested = nested_tags(inside);
    let colon = inside
        .char_indices()
        .find(|(at, c)| *c == ':' && !nested.iter().any(|tag| tag.contains(at)))
        .map_or(inside.len(), |(at, _)| at);
    inside[..colon].trim().to_string()
}

fn hole_in_a_hole_text(name: &str) -> String {
    format!(
        "the hole {name} is inside another hole's tag: a hole's name and instruction hold values only"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use sorcerer_core::domain::template_blocks::Datum;

    #[test]
    fn values_in_a_hole_are_filled_and_the_written_name_kept() {
        let item = Datum::Record(BTreeMap::from([(
            "name".to_string(),
            Datum::Text("LogSet".into()),
        )]));
        let bindings = Bindings::default().with("item", item);
        let filled = holes_filled(
            "a {= ? refuse_{= item|snake =}: block | for {= item =} =} b {= ? plain: expr | x =}",
            &bindings,
        )
        .unwrap();
        assert_eq!(
            filled.text,
            "a {= ? refuse_log_set: block | for LogSet =} b {= ? plain: expr | x =}"
        );
        assert_eq!(
            filled.written_name("refuse_log_set"),
            "refuse_{= item|snake =}"
        );
        assert_eq!(filled.written_name("plain"), "plain");
    }

    #[test]
    fn a_loop_in_an_instruction_lists_items() {
        let variant = |name: &str| {
            Datum::Record(BTreeMap::from([(
                "name".to_string(),
                Datum::Text(name.into()),
            )]))
        };
        let bindings = Bindings::default().with(
            "variants",
            Datum::List(vec![variant("NoSuchEntry"), variant("BadReps")]),
        );
        let filled = holes_filled(
            "{= ? r: block | refuses with{= for v in variants =} {= v.name =}{= end =} =}",
            &bindings,
        )
        .unwrap();
        assert_eq!(
            filled.text,
            "{= ? r: block | refuses with NoSuchEntry BadReps =}"
        );
    }

    #[test]
    fn the_load_checks_see_stand_ins() {
        let stood =
            holes_stood_in("{= ? refuse_{= item|snake =}: block | for {= item =} =}").unwrap();
        assert_eq!(stood.text, "{= ? refuse_x: block | for x =}");
        assert_eq!(
            stood.insides,
            [" refuse_{= item.name |snake =}: block | for {= item.name =} "]
        );
        assert_eq!(stood.written_name("refuse_x"), "refuse_{= item|snake =}");
        assert_eq!(
            stood.names_with_values().collect::<Vec<_>>(),
            ["refuse_{= item|snake =}"]
        );
    }
}
