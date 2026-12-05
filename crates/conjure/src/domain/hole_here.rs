//! A spellbook hole on a line of a file: the place a hole stands, whatever the file is, and the
//! guide its placeholder names.

use std::path::PathBuf;

use sorcerer_core::domain::fingerprint::fingerprint;
use sorcerer_core::domain::unit::{Span, Unit, UnitKind};

/// The word a hole's placeholder says before its name in every language: `hole tagline: …`.
const HOLE_WORD: &str = "hole ";

/// The kind of the unit a hole stands in for.
pub const HOLE_KIND: &str = "hole";

/// What a placeholder says before the path of its hole's guide: `… (guide: <path>)`.
const GUIDE_WORDS: &str = "(guide: ";

/// The hole a line holds, as its placeholder reads.
///
/// Example: `todo!("hole to_rows: the rows of one Workout (guide: g/mapping.md)")` is the hole
/// `to_rows`, its instruction `the rows of one Workout`, its guide `g/mapping.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoleHere {
    pub name: String,
    /// The words after the name's colon, up to the guide or the end of the line, as the
    /// placeholder writes them (a closing `")` or ` -->` included when there is no guide).
    pub instruction: String,
    /// The guide's path as written, from the project's root.
    pub guide: Option<PathBuf>,
}

/// The hole on this line (from 1) of the text, with the guide its placeholder names; `None`
/// when the line holds no hole.
pub fn hole_here_at(text: &str, line: u32) -> Option<HoleHere> {
    let line_text = text.lines().nth(line.checked_sub(1)? as usize)?;
    let (name, after) = hole_name_in(line_text)?;
    let after = after.strip_prefix(':').unwrap_or(after);
    let (instruction, guide) = match after.split_once(GUIDE_WORDS) {
        Some((instruction, rest)) => (instruction, guide_path_in(rest)),
        None => (after, None),
    };
    Some(HoleHere {
        name: name.to_string(),
        instruction: instruction.trim().to_string(),
        guide,
    })
}

/// The path up to the `)` that closes `(guide: `; none when nothing is there.
fn guide_path_in(rest: &str) -> Option<PathBuf> {
    let path = rest.split_once(')')?.0.trim();
    (!path.is_empty()).then(|| PathBuf::from(path))
}

/// The hole that stands on this line (from 1) of the text, as a stand-in for the unit the line
/// is in none of: its name is `hole <name>` and its span is the hole's own line. `None` when
/// the line holds no hole. A hole in a function never comes here: the function is the unit.
///
/// Example: line 6 of an HTML page that reads `<!-- hole tagline: one line under the title -->`
/// gives the unit `hole tagline`, lines 6-6.
pub fn hole_unit_at(text: &str, line: u32) -> Option<Unit> {
    let hole = hole_here_at(text, line)?;
    let span = Span {
        start: line,
        end: line,
    };
    Some(Unit {
        name: format!("{HOLE_WORD}{}", hole.name),
        kind: UnitKind::Other(HOLE_KIND.into()),
        span,
        definition: span,
        body: None,
        fingerprint: fingerprint(text, span),
    })
}

/// The kind of the unit a plain line, or the lines selected, stand in for.
pub const LINE_KIND: &str = "line";

/// The place for a line in no unit and on no hole: the line itself, or the selected lines when
/// the person selected some. Its name is `line <n>` (`lines <a>-<b>` for a selection).
///
/// Example: line 4 of a `README`-like page is the unit `line 4`, lines 4-4; a selection of
/// lines 4 to 6 is `lines 4-6`, lines 4-6.
pub fn line_unit_at(text: &str, lines: Span) -> Unit {
    let name = if lines.start == lines.end {
        format!("line {}", lines.start)
    } else {
        format!("lines {}-{}", lines.start, lines.end)
    };
    Unit {
        name,
        kind: UnitKind::Other(LINE_KIND.into()),
        span: lines,
        definition: lines,
        body: None,
        fingerprint: fingerprint(text, lines),
    }
}

/// The name in the first `hole <name>:` on the line: the word `hole`, not the end of a longer
/// word, a name of letters, digits, `_` or `-`, and a colon; with the rest of the line from the
/// colon on.
fn hole_name_in(line: &str) -> Option<(&str, &str)> {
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
        (starts_a_word && named).then(|| after.split_at(name_end))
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
    fn a_placeholder_may_name_its_guide() {
        let text = "x\n    todo!(\"hole to_rows: the rows, in order (guide: a/mapping.md)\")\n";
        let hole = hole_here_at(text, 2).unwrap();
        assert_eq!(hole.name, "to_rows");
        assert_eq!(hole.instruction, "the rows, in order");
        assert_eq!(hole.guide, Some(PathBuf::from("a/mapping.md")));
        assert_eq!(hole_here_at(text, 1), None);
        let plain = hole_here_at("<!-- hole tagline: one line -->\n", 1).unwrap();
        assert_eq!(plain.guide, None);
    }

    #[test]
    fn a_line_or_a_selection_is_its_own_unit() {
        let text = "a\nb\nc\nd\n";
        let one = line_unit_at(text, Span { start: 2, end: 2 });
        assert_eq!(
            (one.name.as_str(), one.span),
            ("line 2", Span { start: 2, end: 2 })
        );
        let some = line_unit_at(text, Span { start: 2, end: 4 });
        assert_eq!(
            (some.name.as_str(), some.span),
            ("lines 2-4", Span { start: 2, end: 4 })
        );
    }

    #[test]
    fn a_word_that_only_ends_in_hole_is_not_a_hole() {
        assert!(hole_unit_at("manhole cover: x\n", 1).is_none());
        assert!(hole_unit_at("a hole in the wall: x\n", 1).is_none());
    }
}
