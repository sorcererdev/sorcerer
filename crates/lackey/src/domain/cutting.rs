//! Cutting regions from what the person changed: the changed lines of a file, laid over its
//! shape (its comments, its units, whether a language covers it), become the regions Jev is
//! asked about. No language is named: comments are what the language's queries capture.

use std::collections::HashSet;

use similar::{DiffOp, DiffTag, TextDiff};
use sorcerer_core::domain::unit::Span;

use crate::domain::region::{Region, RegionPlace};
use crate::domain::triage_context::is_heading;

/// A hunk of more lines than this is not a region: too much for one question.
pub const HUNK_LINES: u32 = 40;

/// A file's shape, from its grammar: its comments' lines, its units (name, lines, and whether
/// the body does nothing yet), the lines its language calls prose and headings, and whether a
/// language read it at all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shape {
    pub comments: Vec<CommentLines>,
    pub units: Vec<ShapeUnit>,
    /// The paragraphs (and other runs of prose) the language's queries capture as `@prose`.
    pub prose: Vec<Span>,
    /// The headings the language's queries capture as `@heading`.
    pub headings: Vec<Span>,
    /// Whether a language covers the file and its grammar parsed it. A file no language
    /// covers, or whose grammar would not load, is cut as prose throughout.
    pub has_language: bool,
}

impl Shape {
    /// Whether the line (from 1) is prose here: in a file no language read, every line; else
    /// a line the language captures as `@prose` or `@heading`.
    fn is_prose(&self, line: u32) -> bool {
        !self.has_language
            || self
                .prose
                .iter()
                .chain(&self.headings)
                .any(|span| span.holds(line))
    }

    /// Whether the line (from 1) is a heading: one the language captures as `@heading`, or in
    /// a file no language read, one that starts with a heading mark (`# Questions`).
    fn is_heading(&self, line: u32, text: &str) -> bool {
        if self.has_language {
            self.headings.iter().any(|span| span.holds(line))
        } else {
            is_heading(text)
        }
    }
}

/// One comment of a file's shape: its lines, whether it has them to itself, and the column it
/// starts at.
///
/// Example: in `let x = 1; // why one?`, the comment's lines are that one line, its place is
/// [`CommentPlace::BesideCode`] and its column is 11.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommentLines {
    pub lines: Span,
    pub place: CommentPlace,
    /// The characters before the comment on its first line (0 for one at the start of a line).
    pub column: u32,
}

/// Whether a comment has its lines to itself, or shares one with code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentPlace {
    /// Nothing but the comment is on its lines: it joins the comments on neighbouring lines.
    OwnLines,
    /// Code is on its first line before it, or on its last line after it
    /// (`x(); // why?`, `/* why? */ x();`): the comment and that code are a region of their
    /// own, joined to no comment above, and only to comments below that line up under it.
    BesideCode,
}

/// One unit of a file's shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeUnit {
    pub name: String,
    pub lines: Span,
    pub is_stub: bool,
}

/// What the person changed in a file since the last look: the lines they typed, as runs of
/// the new text, and the places where they deleted whole lines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PersonsChanges {
    /// The runs of lines (from 1) of the new text the person typed.
    pub typed: Vec<Span>,
    /// The places where whole lines of the person's went, in file order.
    pub deletions: Vec<Deletion>,
}

/// A place where whole lines were deleted: between line `above` of the new text and the line
/// after it. `above` is 0 when the lines went from the top of the file.
///
/// Example: from `a\nb\nc\n` to `a\nc\n`, the deletion is between line 1 (`a`) and line 2
/// (`c`), so `above` is 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Deletion {
    pub above: u32,
}

/// What the person changed between `before` and `after`. A change is left out when it is not
/// the person's typing:
///
/// - a line a tool landed in the file a moment ago (it is in `landed_by_tools`: spellbook's
///   sync, a conjure step, a lackey task), or a change that is neighbouring tool lines
///   laid out again;
/// - a line that was already in the file (moved, as a formatter sorting imports does, or
///   re-indented);
/// - a change that is the old lines laid out again: the same text once the layout is taken
///   out (a formatter rewrapping a call, adding or dropping brackets, a trailing comma or blank
///   lines, or changing quote marks);
/// - a line of layout only (blank, or a closing bracket).
///
/// A deletion is left out the same way when every line it took is still in the file (it
/// moved) or is a tool's (the person deleted an answer lackey put there).
///
/// Lines are compared by their [`layout_free`] text, so `x = ('a',)` and `x = "a"` are the same.
///
/// Example: from `a\nb\nc\n` to `a\nB\nc\nd\n`, lines 2 and 4 were typed; with `d` landed by a
/// tool, only line 2. From `a\nb\nc\n` to `a\nc\n`, nothing was typed and line `b` was deleted
/// below line 1.
pub fn persons_changes(before: &str, after: &str, landed_by_tools: &[String]) -> PersonsChanges {
    let change = Change::new(before, after, landed_by_tools);
    let diff = TextDiff::from_lines(before, after);
    let persons_ops: Vec<&DiffOp> = diff
        .ops()
        .iter()
        .filter(|op| op.tag() != DiffTag::Equal && !change.laid_out_again(op))
        .collect();
    let typed: Vec<u32> = persons_ops
        .iter()
        .flat_map(|op| change.persons_lines(op))
        .collect();
    PersonsChanges {
        typed: runs_of(&typed),
        deletions: persons_ops
            .iter()
            .filter_map(|op| change.persons_deletion(op))
            .collect(),
    }
}

/// The two texts of a change, their lines, and what is known about them, by layout-free text:
/// which lines were in the file before, which are in it after, which tools landed.
struct Change<'a> {
    before_lines: Vec<&'a str>,
    after_lines: Vec<&'a str>,
    already_there: HashSet<String>,
    still_there: HashSet<String>,
    tool_lines: Vec<String>,
}

impl<'a> Change<'a> {
    fn new(before: &'a str, after: &'a str, landed_by_tools: &[String]) -> Change<'a> {
        let before_lines: Vec<&str> = before.lines().collect();
        let after_lines: Vec<&str> = after.lines().collect();
        Change {
            already_there: before_lines.iter().map(|l| layout_free(l)).collect(),
            still_there: after_lines.iter().map(|l| layout_free(l)).collect(),
            tool_lines: landed_by_tools.iter().map(|l| layout_free(l)).collect(),
            before_lines,
            after_lines,
        }
    }

    /// Whether one change of the diff is the old lines, or neighbouring tool lines, laid out
    /// again.
    fn laid_out_again(&self, op: &DiffOp) -> bool {
        let old = layout_free(&self.before_lines[op.old_range()].concat());
        let new = layout_free(&self.after_lines[op.new_range()].concat());
        old == new || self.run_of_tool_lines(&new)
    }

    /// Whether a layout-free text is some neighbouring tool lines, as noted: a tool's one long
    /// line that a formatter then wrapped over three, say.
    fn run_of_tool_lines(&self, text: &str) -> bool {
        !text.is_empty()
            && (0..self.tool_lines.len()).any(|start| {
                let mut joined = String::new();
                self.tool_lines[start..].iter().any(|line| {
                    joined.push_str(line);
                    joined == text
                })
            })
    }

    /// The person's lines (from 1) of one change of the diff: each new line that is not layout
    /// only, not already in the file and not a tool's. A deletion has none.
    fn persons_lines(&self, op: &DiffOp) -> Vec<u32> {
        op.new_range()
            .filter(|&index| self.persons_line(self.after_lines[index]))
            .map(|index| index as u32 + 1)
            .collect()
    }

    fn persons_line(&self, line: &str) -> bool {
        let line = layout_free(line);
        !line.is_empty() && !self.already_there.contains(&line) && !self.tool_lines.contains(&line)
    }

    /// Where one change of the diff deleted lines of the person's: a change that only took
    /// lines away, when one of them is neither still in the file nor a tool's.
    fn persons_deletion(&self, op: &DiffOp) -> Option<Deletion> {
        let DiffOp::Delete {
            old_index,
            old_len,
            new_index,
        } = *op
        else {
            return None;
        };
        let theirs = self.before_lines[old_index..old_index + old_len]
            .iter()
            .map(|line| layout_free(line))
            .any(|line| !self.still_there.contains(&line) && !self.tool_lines.contains(&line));
        theirs.then_some(Deletion {
            above: new_index as u32,
        })
    }
}

/// Text with its layout taken out: whitespace, brackets, commas, semicolons and quote marks,
/// which formatters add, drop and change without changing what the text says. No language is
/// named: these are the marks code in most languages is laid out with.
///
/// Example: `f(\n    "a",\n)` and `f('a')` are both `fa`.
pub fn layout_free(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && !"()[]{},;'\"`".contains(*c))
        .collect()
}

/// Line numbers, in order, joined into runs of neighbouring lines.
fn runs_of(lines: &[u32]) -> Vec<Span> {
    lines.iter().fold(Vec::new(), |mut runs: Vec<Span>, &line| {
        match runs.last_mut() {
            Some(last) if line <= last.end + 1 => last.end = last.end.max(line),
            _ => runs.push(Span {
                start: line,
                end: line,
            }),
        }
        runs
    })
}

/// The regions the changed lines of a file make, in file order, each once:
///
/// 1. a comment block (comments on neighbouring lines, joined) touching a changed line;
/// 2. in prose (a file no language read, or the lines its language captures as `@prose` or
///    `@heading`), a paragraph (lines between blank lines) touching one; a paragraph that is
///    only headings is left out when the change touches another paragraph, which reads it as
///    its section;
/// 3. a unit whose body does nothing yet, when its lines changed;
/// 4. the rest of a changed run, outside comments, when it holds a letter and is at most 40
///    lines;
/// 5. a comment block or a paragraph that lines were deleted from inside, keeping lines of it
///    on both sides: its text is new, so it may mean something new.
///
/// Any other deletion makes no region: nothing the person wrote is left to ask about. Deleting
/// a question and the answer under it leaves the code that follows untouched, so that code is
/// no region.
///
/// Example: in a file of two functions, typing a comment above the second and a line in its
/// body gives a comment region and a hunk region, both naming the second function.
pub fn regions_of(file: &str, text: &str, changes: &PersonsChanges, shape: &Shape) -> Vec<Region> {
    let lines: Vec<&str> = text.lines().collect();
    let line_text = |span: Span| -> String {
        lines[(span.start - 1) as usize..span.end.min(lines.len() as u32) as usize]
            .iter()
            .map(|line| format!("{line}\n"))
            .collect()
    };
    let unit_of = |span: Span| innermost_unit(shape, span).map(|unit| unit.name.clone());
    let mut regions: Vec<Region> = Vec::new();
    let mut add = |span: Span, place: RegionPlace| {
        let region = Region::new(file, span, &line_text(span), place, unit_of(span));
        if !regions.iter().any(|known| known.id == region.id) {
            regions.push(region);
        }
    };
    let blocks = comment_blocks(&shape.comments);
    let runs: Vec<Span> = changes
        .typed
        .iter()
        .filter(|run| run.start as usize <= lines.len())
        .copied()
        .collect();
    for run in &runs {
        for block in blocks.iter().filter(|block| overlaps(block, run)) {
            add(*block, RegionPlace::Comment);
        }
    }
    let (prose_runs, code_runs) = prose_and_code(&runs, shape, &blocks);
    // over every run at once: a heading and the question under it are two runs, the blank
    // line between them not being the person's typing
    let paragraphs = prose_runs
        .iter()
        .flat_map(|run| paragraphs_touching(&lines, *run))
        .collect();
    for paragraph in without_lone_headings(&lines, shape, paragraphs) {
        add(paragraph, RegionPlace::Prose);
    }
    for run in &code_runs {
        let stubs = shape
            .units
            .iter()
            .filter(|unit| unit.is_stub && overlaps(&unit.lines, run));
        for stub in stubs {
            add(stub.lines, RegionPlace::Stub);
        }
        for hunk in outside_comments(*run, &blocks) {
            let span_text = line_text(hunk);
            let in_a_stub = shape
                .units
                .iter()
                .any(|unit| unit.is_stub && unit.lines.contains(&hunk));
            if !in_a_stub
                && hunk.end - hunk.start < HUNK_LINES
                && span_text.chars().any(char::is_alphabetic)
            {
                add(hunk, RegionPlace::Hunk);
            }
        }
    }
    for deletion in &changes.deletions {
        if let Some((span, place)) = deleted_from_inside(*deletion, &lines, shape, &blocks) {
            add(span, place);
        }
    }
    regions.sort_by_key(|region| region.lines.start);
    regions
}

/// The comment block or paragraph a deletion took lines from inside, with its place: the
/// lines above and below the deletion are in the same block, or both prose in one paragraph.
///
/// Example: deleting the middle line of a three-line comment gives the two lines left; deleting
/// the last line of a comment, with code below it, gives nothing.
fn deleted_from_inside(
    deletion: Deletion,
    lines: &[&str],
    shape: &Shape,
    blocks: &[Span],
) -> Option<(Span, RegionPlace)> {
    let (above, below) = (deletion.above, deletion.above + 1);
    if above == 0 || below as usize > lines.len() {
        return None;
    }
    if let Some(block) = blocks
        .iter()
        .find(|block| block.holds(above) && block.holds(below))
    {
        return Some((*block, RegionPlace::Comment));
    }
    let in_a_paragraph = |line: u32| {
        shape.is_prose(line)
            && !blocks.iter().any(|block| block.holds(line))
            && !lines[line as usize - 1].trim().is_empty()
    };
    (in_a_paragraph(above) && in_a_paragraph(below))
        .then(|| {
            paragraphs_touching(
                lines,
                Span {
                    start: above,
                    end: above,
                },
            )
        })
        .and_then(|paragraphs| paragraphs.into_iter().next())
        .map(|paragraph| (paragraph, RegionPlace::Prose))
}

/// The comments joined into blocks, in file order. A comment that has its lines to itself joins
/// the block on the line before, unless that block starts beside code: then it joins only when
/// it starts at the same column, carrying on the comment above. A comment that shares a line
/// with code joins nothing above it.
///
/// Example: a doc comment on lines 1 and 2, a blank line 3, and `use a; // why?` on line 4
/// make blocks 1–2 and 4–4. A comment on line 5 lined up under `// why?` makes the second
/// block 4–5; one at the start of line 5 is a block of its own.
fn comment_blocks(comments: &[CommentLines]) -> Vec<Span> {
    let mut sorted = comments.to_vec();
    sorted.sort_by_key(|comment| comment.lines);
    sorted
        .into_iter()
        .fold(Vec::new(), |mut blocks: Vec<CommentBlock>, comment| {
            match blocks.last_mut() {
                Some(last) if comment.joins(last) => {
                    last.lines.end = last.lines.end.max(comment.lines.end);
                }
                _ => blocks.push(CommentBlock {
                    lines: comment.lines,
                    first: comment,
                }),
            }
            blocks
        })
        .into_iter()
        .map(|block| block.lines)
        .collect()
}

/// Comments joined so far: their lines, and the first of them, which says how others join.
struct CommentBlock {
    lines: Span,
    first: CommentLines,
}

impl CommentLines {
    /// Whether this comment joins the block before it: it has its lines to itself, it starts
    /// on or right after the block's last line, and the block is on lines of its own too or
    /// starts beside code at this comment's column.
    fn joins(&self, block: &CommentBlock) -> bool {
        let lines_up = match block.first.place {
            CommentPlace::OwnLines => true,
            CommentPlace::BesideCode => self.column == block.first.column,
        };
        self.place == CommentPlace::OwnLines && self.lines.start <= block.lines.end + 1 && lines_up
    }
}

fn overlaps(a: &Span, b: &Span) -> bool {
    a.start <= b.end && b.start <= a.end
}

/// The changed runs split into their prose parts and their code parts. A line in a comment
/// block is not prose (the block is a region of its own); in a file no language read, every
/// line is prose and none is code.
fn prose_and_code(runs: &[Span], shape: &Shape, blocks: &[Span]) -> (Vec<Span>, Vec<Span>) {
    let in_a_comment = |line: u32| blocks.iter().any(|block| block.holds(line));
    let prose = runs
        .iter()
        .flat_map(|run| parts_where(*run, |line| shape.is_prose(line) && !in_a_comment(line)))
        .collect();
    let code = runs
        .iter()
        .flat_map(|run| parts_where(*run, |line| !shape.is_prose(line)))
        .collect();
    (prose, code)
}

/// The parts of a run that no comment block covers.
fn outside_comments(run: Span, blocks: &[Span]) -> Vec<Span> {
    parts_where(run, |line| !blocks.iter().any(|block| block.holds(line)))
}

/// The parts of a run whose lines `keep` accepts, as runs of neighbouring lines.
fn parts_where(run: Span, keep: impl Fn(u32) -> bool) -> Vec<Span> {
    (run.start..=run.end).fold(Vec::new(), |mut parts: Vec<Span>, line| {
        if !keep(line) {
            return parts;
        }
        match parts.last_mut() {
            Some(last) if last.end + 1 == line => last.end = line,
            _ => parts.push(Span {
                start: line,
                end: line,
            }),
        }
        parts
    })
}

/// The paragraphs (runs of lines that are not blank) touching a run.
fn paragraphs_touching(lines: &[&str], run: Span) -> Vec<Span> {
    let blank = |line: u32| {
        lines
            .get(line as usize - 1)
            .is_none_or(|text| text.trim().is_empty())
    };
    let mut found = Vec::new();
    let mut line = run.start;
    while line <= run.end && line as usize <= lines.len() {
        if blank(line) {
            line += 1;
            continue;
        }
        let mut start = line;
        while start > 1 && !blank(start - 1) {
            start -= 1;
        }
        let mut end = line;
        while (end as usize) < lines.len() && !blank(end + 1) {
            end += 1;
        }
        found.push(Span { start, end });
        line = end + 1;
    }
    found
}

/// The paragraphs less those made only of headings, when any other is left: the heading is
/// then the section of the paragraph under it (Jev is told it), not a region of its own.
///
/// Example: a new note `# Questions`, a blank line, then `What does average return?` gives
/// one region, the question, so it is answered once; a heading typed alone stays a region.
fn without_lone_headings(lines: &[&str], shape: &Shape, paragraphs: Vec<Span>) -> Vec<Span> {
    let only_headings = |paragraph: &Span| {
        (paragraph.start..=paragraph.end)
            .all(|line| shape.is_heading(line, lines[line as usize - 1]))
    };
    if paragraphs.iter().all(only_headings) {
        return paragraphs;
    }
    paragraphs
        .into_iter()
        .filter(|paragraph| !only_headings(paragraph))
        .collect()
}

/// The smallest unit holding the span.
fn innermost_unit(shape: &Shape, span: Span) -> Option<&ShapeUnit> {
    shape
        .units
        .iter()
        .filter(|unit| unit.lines.contains(&span))
        .min_by_key(|unit| unit.lines.end - unit.lines.start)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(start: u32, end: u32) -> Span {
        Span { start, end }
    }

    /// Changes that are these runs typed, and no deletion.
    fn typed(runs: &[Span]) -> PersonsChanges {
        PersonsChanges {
            typed: runs.to_vec(),
            deletions: Vec::new(),
        }
    }

    fn own_lines(start: u32, end: u32) -> CommentLines {
        own_lines_at(start, end, 0)
    }

    fn own_lines_at(start: u32, end: u32, column: u32) -> CommentLines {
        CommentLines {
            lines: span(start, end),
            place: CommentPlace::OwnLines,
            column,
        }
    }

    fn beside_code(start: u32, end: u32) -> CommentLines {
        beside_code_at(start, end, 7)
    }

    fn beside_code_at(start: u32, end: u32, column: u32) -> CommentLines {
        CommentLines {
            lines: span(start, end),
            place: CommentPlace::BesideCode,
            column,
        }
    }

    fn unit(name: &str, lines: Span, is_stub: bool) -> ShapeUnit {
        ShapeUnit {
            name: name.into(),
            lines,
            is_stub,
        }
    }

    #[test]
    fn changed_lines_are_runs_in_the_new_text() {
        let none: Vec<String> = Vec::new();
        assert_eq!(
            persons_changes("a\nb\nc\n", "a\nB\nc\nd\n", &none),
            typed(&[span(2, 2), span(4, 4)])
        );
        assert_eq!(
            persons_changes("a\nb\nc\n", "a\nc\n", &none),
            PersonsChanges {
                typed: Vec::new(),
                deletions: vec![Deletion { above: 1 }],
            }
        );
        assert_eq!(
            persons_changes("a\n", "a\n", &none),
            PersonsChanges::default()
        );
    }

    #[test]
    fn a_deletion_of_lines_moved_or_landed_by_a_tool_is_not_the_persons() {
        let answer = vec!["# Tax is added at checkout.".to_string()];
        // the person's question and the tool's answer under it: the question was theirs
        assert_eq!(
            persons_changes(
                "q()\n# why?\n# Tax is added at checkout.\nx()\n",
                "q()\nx()\n",
                &answer
            )
            .deletions,
            [Deletion { above: 1 }]
        );
        // the tool's answer alone
        assert_eq!(
            persons_changes(
                "q()\n# Tax is added at checkout.\nx()\n",
                "q()\nx()\n",
                &answer
            ),
            PersonsChanges::default()
        );
        // a line moved down: deleted here, typed there, and it was in the file
        assert_eq!(
            persons_changes("a()\nb()\nc()\n", "b()\nc()\na()\n", &answer),
            PersonsChanges::default()
        );
    }

    #[test]
    fn what_tools_landed_moved_or_reflowed_is_not_the_persons() {
        let landed = vec!["pub mod clock;".to_string()];
        // a tool's line beside the person's
        assert_eq!(
            persons_changes(
                "pub mod a;\n",
                "pub mod a;\npub mod clock;\n# why?\n",
                &landed
            ),
            typed(&[span(3, 3)])
        );
        // imports sorted: the lines were there
        assert!(
            persons_changes(
                "import b\nimport a\nx = 1\n",
                "import a\nimport b\nx = 1\n",
                &landed
            )
            .typed
            .is_empty()
        );
        // a call rewrapped with a trailing comma, and a blank line added
        let one = "f(alpha, beta)\n";
        let wrapped = "f(\n    alpha,\n    beta,\n)\n\n";
        assert_eq!(
            persons_changes(one, wrapped, &landed),
            PersonsChanges::default()
        );
        // a tool's one line, wrapped by the formatter before anyone looked
        let tool_line = vec!["from shop.ports.clock import SystemClock".to_string()];
        assert!(
            persons_changes(
                "x = 1\n",
                "from shop.ports.clock import (\n    SystemClock,\n)\nx = 1\n",
                &tool_line
            )
            .typed
            .is_empty()
        );
        // brackets dropped and quotes changed
        assert_eq!(
            persons_changes("x = (\n    'a'\n)\n", "x = \"a\"\n", &landed),
            PersonsChanges::default()
        );
    }

    #[test]
    fn a_changed_comment_is_its_whole_block_and_code_beside_it_a_hunk() {
        let text = "f():\n  // why is this\n  // slow?\n  call()\n";
        let shape = Shape {
            comments: vec![own_lines(2, 2), own_lines(3, 3)],
            units: vec![unit("f", span(1, 4), false)],
            has_language: true,
            ..Shape::default()
        };
        let regions = regions_of("a.txt", text, &typed(&[span(3, 4)]), &shape);
        assert_eq!(regions.len(), 2);
        assert_eq!(
            (regions[0].place, regions[0].lines),
            (RegionPlace::Comment, span(2, 3))
        );
        assert_eq!(regions[0].text, "  // why is this\n  // slow?\n");
        assert_eq!(regions[0].unit.as_deref(), Some("f"));
        assert_eq!(
            (regions[1].place, regions[1].lines),
            (RegionPlace::Hunk, span(4, 4))
        );
    }

    #[test]
    fn a_comment_after_code_is_its_own_region_not_joined_to_the_block_above() {
        let text = "// one\n// two\n// three\n// four\n// five\n\nuse a; // why not?\n";
        let doc_block = (1..=5).map(|line| own_lines(line, line));
        let shape = Shape {
            comments: doc_block.chain([beside_code(7, 7)]).collect(),
            has_language: true,
            ..Shape::default()
        };
        let regions = regions_of("a.txt", text, &typed(&[span(7, 7)]), &shape);
        assert_eq!(regions.len(), 1);
        assert_eq!(
            (regions[0].place, regions[0].lines),
            (RegionPlace::Comment, span(7, 7))
        );
        assert_eq!(regions[0].text, "use a; // why not?\n");
    }

    #[test]
    fn a_comment_beside_code_joins_nothing_above_or_out_of_line() {
        let comments = [own_lines(1, 1), beside_code(2, 2), own_lines(3, 3)];
        assert_eq!(
            comment_blocks(&comments),
            [span(1, 1), span(2, 2), span(3, 3)]
        );
    }

    #[test]
    fn a_comment_lined_up_under_a_comment_beside_code_carries_it_on() {
        let comments = [
            beside_code_at(1, 1, 11),
            own_lines_at(2, 2, 11),
            own_lines_at(3, 3, 11),
            own_lines_at(4, 4, 0),
        ];
        assert_eq!(comment_blocks(&comments), [span(1, 3), span(4, 4)]);
    }

    #[test]
    fn comment_blocks_apart_by_a_blank_line_stay_apart() {
        let comments = [own_lines(1, 1), own_lines(2, 2), own_lines(4, 5)];
        assert_eq!(comment_blocks(&comments), [span(1, 2), span(4, 5)]);
    }

    /// 2026-12-04: deleting a question and lackey's answer under it, at the end of a doc
    /// comment, made a hunk of the untouched function line after them, and Jev's weak verdict
    /// on it was offered as a task.
    #[test]
    fn a_deletion_makes_no_region_unless_it_leaves_a_block_on_both_sides() {
        let before = "/// Answers a saved file.\n/// Why is it called that?\n// It runs on save.\n// — lackey\nfn answer_saved() {}\n";
        let after = "/// Answers a saved file.\nfn answer_saved() {}\n";
        let landed = vec!["// It runs on save.".to_string(), "// — lackey".to_string()];
        let shape = Shape {
            comments: vec![own_lines(1, 1)],
            units: vec![unit("answer_saved", span(2, 2), false)],
            has_language: true,
            ..Shape::default()
        };
        let changes = persons_changes(before, after, &landed);
        assert!(regions_of("a.txt", after, &changes, &shape).is_empty());

        // a line deleted from inside a comment block: the block left is new text
        let inside = "// one\n// three\nx()\n";
        let shape = Shape {
            comments: vec![own_lines(1, 1), own_lines(2, 2)],
            has_language: true,
            ..Shape::default()
        };
        let changes = persons_changes("// one\n// two\n// three\nx()\n", inside, &[]);
        let regions = regions_of("a.txt", inside, &changes, &shape);
        let found: Vec<(RegionPlace, Span)> = regions
            .iter()
            .map(|region| (region.place, region.lines))
            .collect();
        assert_eq!(found, [(RegionPlace::Comment, span(1, 2))]);

        // in prose: a line deleted inside a paragraph cuts it again, a whole paragraph nothing
        let notes = "First line.\nThird line.\n\nNext.\n";
        let changes = persons_changes(
            "First line.\nSecond line.\nThird line.\n\nNext.\n",
            notes,
            &[],
        );
        let regions = regions_of("notes.txt", notes, &changes, &Shape::default());
        assert_eq!(regions.len(), 1);
        assert_eq!(
            (regions[0].place, regions[0].lines),
            (RegionPlace::Prose, span(1, 2))
        );
        let changes = persons_changes("Gone.\n\nNext.\n", "Next.\n", &[]);
        assert!(regions_of("notes.txt", "Next.\n", &changes, &Shape::default()).is_empty());
    }

    #[test]
    fn a_stub_is_one_region_and_its_body_no_hunk() {
        let text = "g():\n  nothing\n";
        let shape = Shape {
            comments: Vec::new(),
            units: vec![unit("g", span(1, 2), true)],
            has_language: true,
            ..Shape::default()
        };
        let regions = regions_of("a.txt", text, &typed(&[span(1, 2)]), &shape);
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].place, RegionPlace::Stub);
    }

    #[test]
    fn prose_is_cut_by_paragraph() {
        let text = "One idea.\nStill it.\n\nAnother.\n";
        let regions = regions_of("notes.txt", text, &typed(&[span(2, 2)]), &Shape::default());
        assert_eq!(regions.len(), 1);
        assert_eq!(
            (regions[0].place, regions[0].lines),
            (RegionPlace::Prose, span(1, 2))
        );
    }

    #[test]
    fn a_heading_over_a_new_question_is_its_section_not_a_second_region() {
        let text = "# Questions\n\nWhat does average return for one price?\n";
        let regions = regions_of(
            "mine.md",
            text,
            &typed(&[span(1, 1), span(3, 3)]),
            &Shape::default(),
        );
        let lines: Vec<Span> = regions.iter().map(|region| region.lines).collect();
        assert_eq!(lines, [span(3, 3)]);
        let alone = regions_of(
            "mine.md",
            "# Ideas\n",
            &typed(&[span(1, 1)]),
            &Shape::default(),
        );
        assert_eq!(alone.len(), 1, "a heading typed alone is still a region");
    }

    #[test]
    fn in_a_language_prose_is_what_its_queries_capture_and_the_rest_is_code() {
        // a markup file: a heading, a paragraph, and a block the language calls neither
        let text = "Title\n\nWhat does it return?\n\n<x>\n";
        let shape = Shape {
            prose: vec![span(3, 3)],
            headings: vec![span(1, 1)],
            has_language: true,
            ..Shape::default()
        };
        let regions = regions_of(
            "a.page",
            text,
            &typed(&[span(1, 1), span(3, 3), span(5, 5)]),
            &shape,
        );
        let found: Vec<(RegionPlace, Span)> = regions
            .iter()
            .map(|region| (region.place, region.lines))
            .collect();
        assert_eq!(
            found,
            [
                (RegionPlace::Prose, span(3, 3)),
                (RegionPlace::Hunk, span(5, 5))
            ],
            "the heading is the paragraph's section, not a region of its own"
        );
    }

    #[test]
    fn a_heading_the_language_captures_is_one_even_without_a_heading_mark() {
        let shape = Shape {
            headings: vec![span(1, 2)],
            has_language: true,
            ..Shape::default()
        };
        let alone = regions_of("a.page", "Title\n=====\n", &typed(&[span(1, 2)]), &shape);
        assert_eq!(alone.len(), 1);
        assert_eq!(alone[0].place, RegionPlace::Prose);
    }

    #[test]
    fn a_hunk_with_no_letter_or_too_long_is_nothing() {
        let shape = Shape {
            has_language: true,
            ..Shape::default()
        };
        assert!(regions_of("a.txt", "}\n)\n", &typed(&[span(1, 2)]), &shape).is_empty());
        let long = "x\n".repeat(50);
        assert!(regions_of("a.txt", &long, &typed(&[span(1, 50)]), &shape).is_empty());
    }
}
