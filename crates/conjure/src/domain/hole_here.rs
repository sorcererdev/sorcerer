//! A spellbook hole on a line of a file: the place a hole stands, whatever the file is.

use sorcerer_core::domain::fingerprint::fingerprint;
use sorcerer_core::domain::unit::{Span, Unit, UnitKind};

/// The word a hole's placeholder says before its name in every language: `hole tagline: …`.
const HOLE_WORD: &str = "hole ";

/// The kind of the unit a hole stands in for.
pub const HOLE_KIND: &str = "hole";

/// The hole that stands on this line (from 1) of the text, as a stand-in for the unit the line
/// is in none of: its name is `hole <name>` and its span is the hole's own line. `None` when
/// the line holds no hole. A hole in a function never comes here: the function is the unit.
///
/// Example: line 6 of an HTML page that reads `<!-- hole tagline: one line under the title -->`
/// gives the unit `hole tagline`, lines 6-6.
pub fn hole_unit_at(text: &str, line: u32) -> Option<Unit> {
    let line_text = text.lines().nth(line.checked_sub(1)? as usize)?;
    let name = hole_name_in(line_text)?;
    let span = Span {
        start: line,
        end: line,
    };
    Some(Unit {
        name: format!("{HOLE_WORD}{name}"),
        kind: UnitKind::Other(HOLE_KIND.into()),
        span,
        body: None,
        fingerprint: fingerprint(text, span),
    })
}

/// The name in the first `hole <name>:` on the line: the word `hole`, not the end of a longer
/// word, a name of letters, digits, `_` or `-`, and a colon.
fn hole_name_in(line: &str) -> Option<&str> {
    line.match_indices(HOLE_WORD).find_map(|(at, _)| {
        let starts_a_word = line[..at]
            .chars()
            .next_back()
            .is_none_or(|before| !before.is_alphanumeric() && before != '_');
        let after = &line[at + HOLE_WORD.len()..];
        let name_end = after
            .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-'))
            .unwrap_or(after.len());
        let named = name_end > 0 && after[name_end..].starts_with(':');
        (starts_a_word && named).then(|| &after[..name_end])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hole_in_any_comment_or_string_form_is_found_by_its_line() {
        let text = "<h1>x</h1>\n  <!-- hole tagline: one line -->\ntodo!(\"hole best_set: sql\")\n";
        let first = hole_unit_at(text, 2).unwrap();
        assert_eq!(first.name, "hole tagline");
        assert_eq!(first.span, Span { start: 2, end: 2 });
        assert_eq!(hole_unit_at(text, 3).unwrap().name, "hole best_set");
        assert!(hole_unit_at(text, 1).is_none());
        assert!(hole_unit_at(text, 4).is_none());
        assert!(hole_unit_at(text, 0).is_none());
    }

    #[test]
    fn a_word_that_only_ends_in_hole_is_not_a_hole() {
        assert!(hole_unit_at("manhole cover: x\n", 1).is_none());
        assert!(hole_unit_at("a hole in the wall: x\n", 1).is_none());
    }
}
