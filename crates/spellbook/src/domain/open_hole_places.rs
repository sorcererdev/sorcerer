//! Whether a hole is still open: its placeholder still in the file, and on which line now.

use std::ops::Range;

use crate::domain::record::OpenHole;

/// How far from its recorded line a short placeholder is looked for, in lines.
pub const NEARBY_LINES: u32 = 20;

/// The line (from 1) where the hole's placeholder is now, or `None` when it is gone. A
/// placeholder that says `hole <name>:` is found by that text anywhere in the file, nearest the
/// recorded line first. A short one (`todo_field`) must stand between the same signs as when it
/// was written. On the recorded line that is all it takes, so editing the rest of the line does
/// not close the hole; on any other line it must also stand in a line that still holds the pieces
/// of the line it was written in (`OpenHole::frame`). With those pieces it is looked for
/// anywhere in the file, nearest the recorded line first, so it is found again however far the
/// lines moved, and in a file now shorter than the recorded line too. A hole recorded with no
/// pieces (from an old `holes.json`, or a placeholder alone on its line or on a line of holes
/// only, which leaves nothing else on the line to recognise) is looked for only on the recorded
/// line and the lines around it, at most [`NEARBY_LINES`] away.
///
/// Example: `todo_field` recorded at line 10 and now on line 12 (two lines were added above) is
/// open at 12; once someone writes `id: str` there, it is gone, and when they undo that after
/// adding 30 more lines above, it is open at 42 again.
pub fn still_open(hole: &OpenHole, text: &str) -> Option<u32> {
    let lines: Vec<&str> = text.lines().collect();
    let marker = format!("hole {}:", hole.name);
    let marked = hole.placeholder.contains(&marker);
    let whole_file = Search::whole_file(hole.line, lines.len());
    let (needle, search) = if marked {
        (marker.as_str(), whole_file)
    } else if hole.frame.is_empty() {
        (hole.placeholder.as_str(), Search::nearby(hole.line))
    } else {
        (hole.placeholder.as_str(), whole_file)
    };
    // A short placeholder also has to stand between the same signs as when it was written, so
    // `()` in `Result<(), E>` is not the `()` of `pub id: (),`.
    let edges = if marked { "" } else { hole.edges.as_str() };
    if needle.trim().is_empty() {
        return None;
    }
    search.lines_nearest().find(|line| {
        let row = line.checked_sub(1).and_then(|at| lines.get(at as usize));
        row.is_some_and(|row| {
            whole_match_at(row, needle, edges).is_some()
                && (marked || *line == hole.line || row_has_the_pieces(row, &hole.frame))
        })
    })
}

/// For each hole and the line it was found on (`None` when it was not), the line it keeps: a
/// line two holes of the same file, name and placeholder were both found on belongs to the one
/// whose recorded line is nearer, and the other keeps `None`. When both are as near, the one
/// recorded further down keeps it. Two holes recorded on the same line keep it both.
///
/// Example: `field` recorded at lines 1 and 2, the first one filled in: both are found at line 2,
/// and line 2 stays with the second, which was recorded there. Recorded at lines 10 and 12 and
/// both found at line 11, line 11 stays with the one recorded at 12.
pub fn lines_kept(found: &[(&OpenHole, Option<u32>)]) -> Vec<Option<u32>> {
    found
        .iter()
        .map(|(hole, line)| {
            let line = (*line)?;
            let outdone = found.iter().any(|(other, other_line)| {
                *other_line == Some(line)
                    && other.file == hole.file
                    && other.name == hole.name
                    && other.placeholder == hole.placeholder
                    && outdoes(other, hole, line)
            });
            (!outdone).then_some(line)
        })
        .collect()
}

/// Whether `other` has a better claim than `hole` to the line both were found on: its recorded
/// line is nearer, or as near and further down the file. The tie goes to one of the two, so one
/// placeholder is never two open holes; rows recorded on the same line tie for good and keep it
/// both.
fn outdoes(other: &OpenHole, hole: &OpenHole, line: u32) -> bool {
    let distance = |hole: &OpenHole| hole.line.abs_diff(line);
    distance(other) < distance(hole)
        || (distance(other) == distance(hole) && other.line > hole.line)
}

/// Whether the row holds the frame's pieces in order, spaces left out. A short placeholder found
/// away from its recorded line is the hole's only when its line is still the line the hole was
/// written in, so the `()` of another method's `Result<(), E>` does not keep a filled hole open.
/// A hole recorded without a frame matches any row.
fn row_has_the_pieces(row: &str, frame: &[String]) -> bool {
    let squeezed: String = row.split_whitespace().collect();
    let mut rest = squeezed.as_str();
    frame.iter().all(|piece| match rest.find(piece.as_str()) {
        Some(at) => {
            rest = &rest[at + piece.len()..];
            true
        }
        None => false,
    })
}

/// Which lines a placeholder is looked for on: those at most `reach` lines from `from`, nearest
/// first.
#[derive(Clone, Copy)]
struct Search {
    from: u32,
    reach: u32,
}

impl Search {
    /// The recorded line and the lines at most [`NEARBY_LINES`] away from it.
    fn nearby(recorded: u32) -> Search {
        Search {
            from: recorded,
            reach: NEARBY_LINES,
        }
    }

    /// Every line of a file of `length` lines, nearest the recorded line first. A recorded line
    /// past the end starts from the line after the last, which gives the same order (the last
    /// line first, then upwards) and covers line 1 however short the file is now.
    ///
    /// Example: recorded at line 100 in a file now 40 lines long, the lines tried are 40, 39, …,
    /// 1.
    fn whole_file(recorded: u32, length: usize) -> Search {
        let length = u32::try_from(length).unwrap_or(u32::MAX);
        Search {
            from: recorded.min(length.saturating_add(1)),
            reach: length,
        }
    }

    /// The start line, then the lines one away, two away… up to `reach` away (lines from 1).
    fn lines_nearest(self) -> impl Iterator<Item = u32> {
        let Search { from, reach } = self;
        std::iter::once(from).chain((1..=reach).flat_map(move |distance| {
            [from.checked_sub(distance), from.checked_add(distance)]
                .into_iter()
                .flatten()
                .filter(|candidate| *candidate >= 1)
        }))
    }
}

/// Where on the row the needle first stands, not glued to a longer word (`todo_field` is not in
/// `todo_fields`) and between the recorded edges; the byte offset, or `None`.
fn whole_match_at(row: &str, needle: &str, edges: &str) -> Option<usize> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    row.match_indices(needle)
        .find(|(at, _)| {
            let before = row[..*at].chars().next_back();
            let after = row[*at + needle.len()..].chars().next();
            let starts_clean = !needle.starts_with(is_word) || !before.is_some_and(is_word);
            let ends_clean = !needle.ends_with(is_word) || !after.is_some_and(is_word);
            starts_clean && ends_clean && between_the_edges(row, *at, needle.len(), edges)
        })
        .map(|(at, _)| at)
}

/// Where the hole's placeholder stands on its row: the byte range of the whole placeholder (a
/// short one only between its recorded edges), or for a marked one the `hole <name>:` marker.
/// `None` when the row no longer holds it.
///
/// Example: `    todo_field: object` for a hole whose placeholder is `todo_field` is `4..14`.
pub fn placeholder_span(hole: &OpenHole, row: &str) -> Option<Range<usize>> {
    let marker = format!("hole {}:", hole.name);
    let marked = hole.placeholder.contains(&marker);
    let (needle, edges) = if marked {
        (hole.placeholder.as_str(), "")
    } else {
        (hole.placeholder.as_str(), hole.edges.as_str())
    };
    let found = (!needle.trim().is_empty())
        .then(|| whole_match_at(row, needle, edges))
        .flatten()
        .map(|at| at..at + needle.len());
    if found.is_some() || !marked {
        return found;
    }
    whole_match_at(row, &marker, "").map(|at| at..at + marker.len())
}

/// Whether the signs beside the needle at `at` are the recorded `edges` (always, when none).
fn between_the_edges(row: &str, at: usize, len: usize, edges: &str) -> bool {
    let mut wanted = edges.chars();
    let (Some(before), Some(after)) = (wanted.next(), wanted.next()) else {
        return true;
    };
    let seen_before = row[..at].chars().rev().find(|c| !c.is_whitespace());
    let seen_after = row[at + len..].chars().find(|c| !c.is_whitespace());
    seen_before.unwrap_or('\n') == before && seen_after.unwrap_or('\n') == after
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hole(name: &str, placeholder: &str, line: u32) -> OpenHole {
        OpenHole {
            generation: "g".into(),
            generator: "command".into(),
            file: "a.x".into(),
            line,
            name: name.into(),
            kind: "ident".into(),
            instruction: "x".into(),
            guide: None,
            placeholder: placeholder.into(),
            edges: String::new(),
            frame: Vec::new(),
        }
    }

    #[test]
    fn a_short_placeholder_is_found_nearby_as_a_whole_word() {
        let text = "a\nb\nc\n    todo_field: object\n";
        assert_eq!(still_open(&hole("field", "todo_field", 2), text), Some(4));
        assert_eq!(still_open(&hole("field", "todo_fiel", 2), text), None);
        let far = format!("{}todo_field\n", "x\n".repeat(30));
        assert_eq!(still_open(&hole("field", "todo_field", 1), &far), None);
    }

    #[test]
    fn a_marked_placeholder_is_found_anywhere() {
        let text = format!("{}fail(\"hole handle: x\")\n", "x\n".repeat(40));
        assert_eq!(
            still_open(&hole("handle", "fail(\"hole handle: x\")", 1), &text),
            Some(41)
        );
        assert_eq!(
            still_open(&hole("handle", "fail(\"hole handle: x\")", 1), "done\n"),
            None
        );
    }

    #[test]
    fn a_type_placeholder_is_not_the_same_signs_elsewhere() {
        let mut open = hole("type", "()", 2);
        open.edges = ":,".into();
        let filled = "struct A {\n    pub id: String,\n}\nfn f() -> Result<(), E> {\n}\n";
        assert_eq!(still_open(&open, filled), None);
        let waiting = "struct A {\n    pub id: (),\n}\nfn f() -> Result<(), E> {\n}\n";
        assert_eq!(still_open(&open, waiting), Some(2));
    }

    #[test]
    fn the_span_is_where_the_placeholder_stands_on_its_row() {
        let row = "    todo_field: object";
        assert_eq!(
            placeholder_span(&hole("field", "todo_field", 1), row),
            Some(4..14)
        );
        assert_eq!(
            placeholder_span(&hole("field", "todo_field", 1), "    id: str"),
            None
        );
        let call = "    fail(\"hole handle: x\")";
        let marked = hole("handle", "fail(\"hole handle: x\")", 1);
        assert_eq!(placeholder_span(&marked, call), Some(4..call.len()));
        // the placeholder was reworded: only the marker is left to point at
        let reworded = "    fail(\"hole handle: y\")";
        assert_eq!(placeholder_span(&marked, reworded), Some(10..22));
    }

    #[test]
    fn the_span_respects_the_edges() {
        let mut open = hole("type", "()", 1);
        open.edges = ":,".into();
        let row = "fn f() -> Result<(), E> { pub id: (), }";
        assert_eq!(placeholder_span(&open, row), Some(34..36));
    }

    #[test]
    fn a_filled_hole_is_not_the_same_placeholder_on_another_methods_line() {
        let mut open = hole("returns", "()", 3);
        open.edges = "<,".into();
        open.frame = vec!["asyncfn".into(), "(&self)->Result<".into(), ",E>;".into()];
        let filled = "trait T {\n    // x\n    async fn list(&self) -> Result<Vec<X>, E>;\n\n    async fn insert(&self, x: &X) -> Result<(), E>;\n}\n";
        assert_eq!(still_open(&open, filled), None);
        let waiting =
            "trait T {\n    // x\n    // y\n    async fn list(&self) -> Result<(), E>;\n}\n";
        assert_eq!(still_open(&open, waiting), Some(4));
    }

    #[test]
    fn a_placeholder_is_found_in_a_file_now_shorter_than_its_recorded_line() {
        let text = format!("x\nx\nx\nx\n    todo_field: object,\n{}", "x\n".repeat(35));
        let mut framed = hole("field", "todo_field", 100);
        framed.frame = vec![":object,".into()];
        assert_eq!(still_open(&framed, &text), Some(5));
        let marked_text = format!("x\nx\nx\nx\nfail(\"hole handle: x\")\n{}", "x\n".repeat(35));
        let marked = hole("handle", "fail(\"hole handle: x\")", 100);
        assert_eq!(still_open(&marked, &marked_text), Some(5));
    }

    #[test]
    fn a_recorded_line_of_0_is_no_line() {
        assert_eq!(
            still_open(&hole("field", "todo_field", 0), "todo_field\n"),
            Some(1)
        );
    }

    #[test]
    fn two_holes_equally_far_from_one_line_do_not_both_keep_it() {
        let earlier = hole("field", "todo_field", 10);
        let later = hole("field", "todo_field", 12);
        let kept = lines_kept(&[(&earlier, Some(11)), (&later, Some(11))]);
        assert_eq!(kept, vec![None, Some(11)]);
        let same_line = hole("field", "todo_field", 12);
        let kept = lines_kept(&[(&later, Some(11)), (&same_line, Some(11))]);
        assert_eq!(kept, vec![Some(11), Some(11)]);
    }

    #[test]
    fn a_placeholder_of_signs_only_matches_as_text() {
        assert_eq!(still_open(&hole("type", "()", 1), "x: ()\n"), Some(1));
    }
}
