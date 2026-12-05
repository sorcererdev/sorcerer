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

/// The lines of `after` (from 1) the person changed since `before`, as runs. A change is left
/// out when it is not the person's typing:
///
/// - a line a tool landed in the file a moment ago (it is in `landed_by_tools`: spellbook's
///   sync, a conjure step, a lackey task), or a change that is neighbouring tool lines
///   laid out again;
/// - a line that was already in the file (moved, as a formatter sorting imports does, or
///   re-indented);
/// - a change that is the old lines laid out again: the same text once the layout is taken
///   out (a formatter rewrapping a call, adding or dropping brackets, a trailing comma or blank
///   lines, or changing quote marks);
/// - a line of layout only (blank, or a closing bracket);
/// - a deletion: it leaves no words of the person's behind, only lines that were there before.
///   It is not the line after it, or the comment it was in: deleting a question and the answer
///   under it would make the untouched code below a region, and deleting a line from a comment
///   would send the rest of that comment (an old `TODO`, a doc comment, lackey's own answer) to
///   Jev as if it were new.
///
/// Lines are compared by their [`layout_free`] text, so `x = ('a',)` and `x = "a"` are the same.
///
/// Example: from `a\nb\nc\n` to `a\nB\nc\nd\n`, lines 2 and 4 changed; with `d` landed by a
/// tool, only line 2. From `a\nb\nc\n` to `a\nc\n`, none.
pub fn persons_changed_lines(before: &str, after: &str, landed_by_tools: &[String]) -> Vec<Span> {
    let change = Change::new(before, after, landed_by_tools);
    let lines: Vec<u32> = TextDiff::from_lines(before, after)
        .ops()
        .iter()
        .filter(|op| op.tag() != DiffTag::Equal && !change.laid_out_again(op))
        .flat_map(|op| change.persons_lines(op))
        .collect();
    runs_of(&lines)
}

/// The ask the person wrote, which an offer quotes: the run of the region's lines that holds
/// the latest change (a run ends at a blank line, and a line a tool landed is in none), so an
/// ask typed over several saves is whole, and neither lackey's own lines nor an older block
/// above are in it. `None` when no such run has words.
///
/// Example: a comment of three lines at 4-6, the last one just added, gives the three; an
/// older comment above it, after a blank line, is left out.
pub fn persons_words_in(
    region: &Region,
    changed: &[Span],
    after: &str,
    landed_by_tools: &[String],
) -> Option<String> {
    let landed: Vec<String> = landed_by_tools.iter().map(|l| layout_free(l)).collect();
    let in_region = |line: u32| region.lines.start <= line && line <= region.lines.end;
    let changed_now = |line: u32| {
        changed
            .iter()
            .any(|run| run.start <= line && line <= run.end)
    };
    let breaks_a_run = |text: &str| text.trim().is_empty() || landed.contains(&layout_free(text));
    let mut runs: Vec<Vec<(u32, &str)>> = vec![Vec::new()];
    for (line, text) in (1u32..)
        .zip(after.lines())
        .filter(|(line, _)| in_region(*line))
    {
        if breaks_a_run(text) {
            runs.push(Vec::new());
        } else if let Some(run) = runs.last_mut() {
            run.push((line, text));
        }
    }
    let words = runs
        .iter()
        .rev()
        .find(|run| run.iter().any(|(line, _)| changed_now(*line)))?
        .iter()
        .map(|(_, text)| *text)
        .collect::<Vec<_>>()
        .join("\n");
    (!words.trim().is_empty()).then_some(words)
}

/// The two texts of a change, their lines, and what is known about them, by layout-free text:
/// which lines were in the file before and which tools landed.
struct Change<'a> {
    before_lines: Vec<&'a str>,
    after_lines: Vec<&'a str>,
    already_there: HashSet<String>,
    tool_lines: Vec<String>,
}

impl<'a> Change<'a> {
    fn new(before: &'a str, after: &'a str, landed_by_tools: &[String]) -> Change<'a> {
        let before_lines: Vec<&str> = before.lines().collect();
        let after_lines: Vec<&str> = after.lines().collect();
        Change {
            already_there: before_lines.iter().map(|l| layout_free(l)).collect(),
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
    /// only, not already in the file and not a tool's. A deletion has no new line, so none.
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
///    lines.
///
/// Example: in a file of two functions, typing a comment above the second and a line in its
/// body gives a comment region and a hunk region, both naming the second function.
pub fn regions_of(file: &str, text: &str, changed: &[Span], shape: &Shape) -> Vec<Region> {
    let lines: Vec<&str> = text.lines().collect();
    let line_text = |span: Span| -> String {
        lines[(span.start - 1) as usize..span.end.min(lines.len() as u32) as usize]
            .iter()
            .map(|line| format!("{line}\n"))
            .collect()
    };
    let unit_of = |span: Span| innermost_unit(shape, span).map(|unit| unit.name.clone());
    let runs: Vec<Span> = changed
        .iter()
        .filter(|run| run.start as usize <= lines.len())
        .copied()
        .collect();
    let mut regions: Vec<Region> = Vec::new();
    let mut add = |span: Span, place: RegionPlace| {
        let region = Region::new(file, span, &line_text(span), place, unit_of(span))
            .asked_on(last_changed_line(&runs, span));
        if !regions.iter().any(|known| known.id == region.id) {
            regions.push(region);
        }
    };
    let blocks = comment_blocks(&shape.comments);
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
    regions.sort_by_key(|region| region.lines.start);
    regions
}

/// Where the person wrote what the region asks, from 1: the first line, inside the span, of the
/// last changed run that touches it. The span's first line when no run touches it.
///
/// Example: a comment block at lines 1-4 and one changed run, line 4 (a question added under
/// three lines of doc comment), give line 4. A stub typed whole at lines 5-6, from a run 3-6
/// that takes in the blank lines above it, gives line 5, its first.
fn last_changed_line(runs: &[Span], span: Span) -> u32 {
    runs.iter()
        .filter(|run| overlaps(run, &span))
        .max_by_key(|run| run.end)
        .map_or(span.start, |run| run.start.max(span.start))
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
            persons_changed_lines("a\nb\nc\n", "a\nB\nc\nd\n", &none),
            [span(2, 2), span(4, 4)]
        );
        assert!(persons_changed_lines("a\nb\nc\n", "a\nc\n", &none).is_empty());
        assert!(persons_changed_lines("a\n", "a\n", &none).is_empty());
    }

    /// 2026-12-04: deleting a question and lackey's answer under it, at the end of a doc
    /// comment, made a hunk of the untouched function line after them, and Jev's weak verdict
    /// on it was offered as a task. No deletion is the person's change, wherever it is.
    #[test]
    fn a_deletion_is_no_change_of_the_persons() {
        let none: Vec<String> = Vec::new();
        let deleted = |before: &str, after: &str| persons_changed_lines(before, after, &none);
        let doc = "/// Answers a saved file.\n";
        let question = "/// Why is it called that?\n";
        let answer = "// It runs on save.\n// \u{2014} lackey\n";
        let example = "/// Example: a claim the code does not do offers a task.\n";
        let code = "fn answer_saved() {}\n";
        // the question and its answer, at the end of the doc comment, before code
        assert!(
            deleted(
                &[doc, question, answer, code].concat(),
                &[doc, code].concat()
            )
            .is_empty()
        );
        // the question alone, the answer kept
        assert!(
            deleted(
                &[doc, question, answer, code].concat(),
                &[doc, answer, code].concat()
            )
            .is_empty()
        );
        // the question and its answer, from the middle of the doc comment
        assert!(
            deleted(
                &[doc, question, answer, example, code].concat(),
                &[doc, example, code].concat()
            )
            .is_empty()
        );
        // a line of code between two comments, which join
        assert!(
            deleted(
                "// Set up the cart.\nlet cart = new_cart();\n// TODO: add tax here\n",
                "// Set up the cart.\n// TODO: add tax here\n"
            )
            .is_empty()
        );
        // the last line of a file with no newline at its end, which the diff pairs with the
        // line above as a replacement
        assert!(deleted("a\nb\nc", "a\nb").is_empty());
        // a comment's middle lines replaced by a blank line
        assert!(deleted("// one\n// two\n// three\n", "// one\n\n// three\n").is_empty());
    }

    #[test]
    fn what_tools_landed_moved_or_reflowed_is_not_the_persons() {
        let landed = vec!["pub mod clock;".to_string()];
        // a tool's line beside the person's
        assert_eq!(
            persons_changed_lines(
                "pub mod a;\n",
                "pub mod a;\npub mod clock;\n# why?\n",
                &landed
            ),
            [span(3, 3)]
        );
        // imports sorted: the lines were there
        assert!(
            persons_changed_lines(
                "import b\nimport a\nx = 1\n",
                "import a\nimport b\nx = 1\n",
                &landed
            )
            .is_empty()
        );
        // a call rewrapped with a trailing comma, and a blank line added
        let one = "f(alpha, beta)\n";
        let wrapped = "f(\n    alpha,\n    beta,\n)\n\n";
        assert!(persons_changed_lines(one, wrapped, &landed).is_empty());
        // a tool's one line, wrapped by the formatter before anyone looked
        let tool_line = vec!["from shop.ports.clock import SystemClock".to_string()];
        assert!(
            persons_changed_lines(
                "x = 1\n",
                "from shop.ports.clock import (\n    SystemClock,\n)\nx = 1\n",
                &tool_line
            )
            .is_empty()
        );
        // brackets dropped and quotes changed
        assert!(persons_changed_lines("x = (\n    'a'\n)\n", "x = \"a\"\n", &landed).is_empty());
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
        let regions = regions_of("a.txt", text, &[span(3, 4)], &shape);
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
        let regions = regions_of("a.txt", text, &[span(7, 7)], &shape);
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

    #[test]
    fn a_stub_is_one_region_and_its_body_no_hunk() {
        let text = "g():\n  nothing\n";
        let shape = Shape {
            comments: Vec::new(),
            units: vec![unit("g", span(1, 2), true)],
            has_language: true,
            ..Shape::default()
        };
        let regions = regions_of("a.txt", text, &[span(1, 2)], &shape);
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].place, RegionPlace::Stub);
    }

    /// Where each region was asked (its first line plus `asked_at`), in file order.
    fn asked_lines(regions: &[Region]) -> Vec<u32> {
        regions
            .iter()
            .map(|region| region.lines.start + region.asked_at)
            .collect()
    }

    fn comment_block_of(lines: u32) -> Shape {
        Shape {
            comments: (1..=lines).map(|line| own_lines(line, line)).collect(),
            has_language: true,
            ..Shape::default()
        }
    }

    #[test]
    fn a_line_added_at_the_end_of_a_comment_block_is_where_it_was_asked() {
        let text = "// one\n// two\n// three\n// why?\n";
        let regions = regions_of("a.txt", text, &[span(4, 4)], &comment_block_of(4));
        assert_eq!(asked_lines(&regions), [4]);
    }

    #[test]
    fn a_two_line_question_typed_at_once_is_asked_on_its_first_line() {
        let text = "// one\n// why is the tax\n// not counted here?\n";
        let regions = regions_of("a.txt", text, &[span(2, 3)], &comment_block_of(3));
        assert_eq!(asked_lines(&regions), [2]);
    }

    #[test]
    fn of_two_changes_in_one_block_the_later_is_where_it_was_asked() {
        let text = "// one\n// two\n// three\n// why?\n";
        let regions = regions_of(
            "a.txt",
            text,
            &[span(1, 1), span(4, 4)],
            &comment_block_of(4),
        );
        assert_eq!(asked_lines(&regions), [4]);
    }

    #[test]
    fn a_stub_typed_whole_is_asked_on_its_first_line() {
        let text = "x\n\n\ng():\n  nothing\n";
        let shape = Shape {
            units: vec![unit("g", span(4, 5), true)],
            has_language: true,
            ..Shape::default()
        };
        let regions = regions_of("a.txt", text, &[span(2, 5)], &shape);
        assert_eq!(regions[0].place, RegionPlace::Stub);
        assert_eq!(asked_lines(&regions), [4]);
    }

    #[test]
    fn prose_is_cut_by_paragraph() {
        let text = "One idea.\nStill it.\n\nAnother.\n";
        let regions = regions_of("notes.txt", text, &[span(2, 2)], &Shape::default());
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
            &[span(1, 1), span(3, 3)],
            &Shape::default(),
        );
        let lines: Vec<Span> = regions.iter().map(|region| region.lines).collect();
        assert_eq!(lines, [span(3, 3)]);
        let alone = regions_of("mine.md", "# Ideas\n", &[span(1, 1)], &Shape::default());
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
            &[span(1, 1), span(3, 3), span(5, 5)],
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
        let alone = regions_of("a.page", "Title\n=====\n", &[span(1, 2)], &shape);
        assert_eq!(alone.len(), 1);
        assert_eq!(alone[0].place, RegionPlace::Prose);
    }

    #[test]
    fn a_hunk_with_no_letter_or_too_long_is_nothing() {
        let shape = Shape {
            has_language: true,
            ..Shape::default()
        };
        assert!(regions_of("a.txt", "}\n)\n", &[span(1, 2)], &shape).is_empty());
        let long = "x\n".repeat(50);
        assert!(regions_of("a.txt", &long, &[span(1, 50)], &shape).is_empty());
    }

    #[test]
    fn an_ask_typed_over_two_saves_is_quoted_whole_and_not_the_block_above() {
        let after = "# An older note.\n\n# Refuse it.\n# Say so in the failure.\n";
        let region = Region::new(
            "a.txt",
            Span { start: 1, end: 4 },
            after,
            RegionPlace::Comment,
            None,
        );
        let changed = [Span { start: 4, end: 4 }];
        assert_eq!(
            persons_words_in(&region, &changed, after, &[]).as_deref(),
            Some("# Refuse it.\n# Say so in the failure.")
        );
        assert_eq!(persons_words_in(&region, &[], after, &[]), None);
        let landed = ["# Say so in the failure.".to_string()];
        assert_eq!(
            persons_words_in(&region, &[Span { start: 3, end: 4 }], after, &landed).as_deref(),
            Some("# Refuse it.")
        );
        let blank = [Span { start: 2, end: 2 }];
        assert_eq!(persons_words_in(&region, &blank, after, &[]), None);
    }
}
