//! Units: the named definitions a person would point at, such as a function, a method, a
//! class or an impl block. The language's query files find them; this file turns what the
//! queries captured into a list of units. The rules:
//!
//! 1. A definition is a capture named `definition.<kind>` (a kind in [`UNIT_KINDS`]) or
//!    `unit.<anything>` (except `unit.name`), in a match that also captures `@name` (or
//!    `@unit.name`). Its name is the text of those name captures in file order, joined by a
//!    space. The capture written on several nodes of one match is one definition, the run from
//!    the first node to the last (a [`NodeRun`]: Dart's signature and body side by side). A run
//!    captured twice is one definition.
//! 2. Its whole is widened to take in its decorators, attributes, signature or doc comment: to
//!    the earliest-starting `@function.outer` or `@class.outer` run that holds it, ends where it
//!    ends, and is nested in or apart from every other definition (see [`WholeDefinition`]).
//! 3. Its name is qualified one level: the name of the innermost other unit around it, then the
//!    language's `unit_separator`, then its own name (`Order.cancel`, `Order::new`).

use tree_sitter::Node;

use crate::Result;
use crate::domain::captures::{CapturedMatch, Captures, OUTER};
use crate::domain::fingerprint::{Fingerprint, fingerprint};
use crate::domain::language::Loaded;
use crate::domain::node_run::{ByteRange, NodeRun};

/// The `definition.<kind>` captures that are units.
pub const UNIT_KINDS: &[&str] = &[
    "function",
    "method",
    "class",
    "interface",
    "module",
    "type",
    "impl",
    "instance",
];

/// A range of lines, counted from 1, both ends included: lines 3 to 5 are three lines.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

impl Span {
    /// Whether every line of the other span is also in this one.
    pub fn contains(&self, other: &Span) -> bool {
        self.start <= other.start && other.end <= self.end
    }

    /// The span of all of a text's lines, counted from 1 (line 1 to line 1 for an empty text).
    pub fn every_line_of(text: &str) -> Span {
        Span {
            start: 1,
            end: u32::try_from(text.lines().count())
                .unwrap_or(u32::MAX - 1)
                .max(1),
        }
    }

    /// How many lines the span holds.
    pub fn line_count(&self) -> u32 {
        (self.end + 1).saturating_sub(self.start)
    }

    /// Whether the line is in this span.
    pub fn holds(&self, line: u32) -> bool {
        self.start <= line && line <= self.end
    }
}

/// What sort of definition a unit is. A function defined inside a class, impl or type is a
/// `Method`; a kind sorcerer has no name for keeps the query's word (`Other("module")`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum UnitKind {
    Function,
    Method,
    Class,
    Impl,
    Type,
    /// Not a definition: the lines the parser could not read, standing where a unit would
    /// (see `broken_region`).
    BrokenRegion,
    Other(String),
}

/// One named definition in a file.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Unit {
    /// The name, qualified one level by the unit around it: `Order.cancel`, `Order::new`.
    pub name: String,
    pub kind: UnitKind,
    /// All the unit's lines: its decorators, attributes, signature or doc comment, when the
    /// language's queries take them in, and the definition.
    pub span: Span,
    /// The definition's own lines, without what widened it: the `def` line down for a decorated
    /// Python function, the equation for a Haskell function under its signature. `span` holds
    /// it and ends on the same line. The line a unit is declared on is `definition.start`.
    pub definition: Span,
    /// The lines of its body, when `textobjects.scm` captures one (`@function.inner` or
    /// `@class.inner` inside the definition): `None` for a definition with nothing in its body.
    pub body: Option<Span>,
    /// Names the unit's text (all of `span`); see [`fingerprint`].
    pub fingerprint: Fingerprint,
}

/// Finds the units of a file, in file order: by first line, and a unit before the units
/// inside it.
///
/// Example: a file holding class `Order` (lines 1-9) with a decorated method `cancel` (lines
/// 4-9, the decorator on line 4) gives `Order` (lines 1-9, a class), then `Order.cancel`
/// (lines 4-9, a method, its definition lines 5-9), with `.` as the language's separator. When
/// the parser gives up on the file, there are no units.
pub fn units_of(lang: &Loaded, text: &str) -> Result<Vec<Unit>> {
    let Some(tree) = lang.parse(text)? else {
        return Ok(Vec::new());
    };
    let captures = Captures::of(lang, &tree, text);
    let definitions = definitions_of(&captures, text);
    let units = named_units(&definitions, &lang.language.unit_separator, text);
    Ok(in_file_order(units))
}

/// A definition as the queries captured it, before it becomes a unit: the one reader of the
/// unit rules (see the top of this file) for every crate that needs a definition's nodes.
pub struct CapturedDefinition<'t> {
    /// The capture's name, such as `definition.function`.
    pub capture: String,
    /// The bare name, not yet qualified.
    pub name: String,
    /// The definition's own nodes.
    pub definition: NodeRun<'t>,
    /// The definition widened over its decorators, attributes, signature or doc comment.
    pub whole: WholeDefinition,
    /// What `textobjects.scm` captures as its own body (see [`Captures::body_of`]).
    pub body: Vec<Node<'t>>,
}

impl CapturedDefinition<'_> {
    /// The lines of the body: from its first node's first line to its last node's last;
    /// `None` for no body.
    pub fn body_lines(&self) -> Option<Span> {
        let first = self.body.iter().map(|node| lines_of(node).start).min()?;
        let last = self.body.iter().map(|node| lines_of(node).end).max()?;
        Some(Span {
            start: first,
            end: last,
        })
    }
}

/// Every definition the language's queries capture in one file, sorted by where it starts,
/// each run once, each with its whole and its body.
///
/// Example: for Haskell's
///
/// ```text
/// -- | Closes a table.
/// closeTable :: Int -> Int
/// closeTable n = n + 1
/// ```
///
/// there is one definition, `closeTable`: the equation on line 3, its whole lines 1 to 3.
pub fn definitions_of<'t>(captures: &Captures<'t>, text: &str) -> Vec<CapturedDefinition<'t>> {
    let found = one_per_run(reduced_where_they_partly_overlap(found_definitions(
        captures, text,
    )));
    let outers = captures.runs(&OUTER);
    found
        .iter()
        .map(|definition| CapturedDefinition {
            capture: definition.capture.clone(),
            name: definition.name.clone(),
            definition: definition.run.clone(),
            whole: WholeDefinition::of(&definition.run, &found, &outers),
            body: captures.body_of(&definition.run),
        })
        .collect()
}

/// A definition one match captured: its capture's name, its name and its nodes.
struct FoundDefinition<'t> {
    capture: String,
    name: String,
    run: NodeRun<'t>,
}

/// The definition of every match that captures one and a name, in match order.
fn found_definitions<'t>(captures: &Captures<'t>, text: &str) -> Vec<FoundDefinition<'t>> {
    captures
        .matches()
        .iter()
        .filter_map(|found| definition_in(found, text))
        .collect()
}

/// The match's definition: the nodes under its unit capture and the text of its name
/// captures, in file order joined by a space. When a match writes two different unit captures,
/// the last one counts. `None` when it has no unit capture or no name.
fn definition_in<'t>(found: &CapturedMatch<'t>, text: &str) -> Option<FoundDefinition<'t>> {
    let capture = found
        .iter()
        .rev()
        .map(|(capture, _)| capture.as_str())
        .find(|capture| is_unit_capture(capture))?;
    let nodes = found
        .iter()
        .filter(|(name, _)| name == capture)
        .map(|(_, node)| *node)
        .collect();
    let name = name_in(found, text)?;
    Some(FoundDefinition {
        capture: capture.to_string(),
        name,
        run: NodeRun::of(nodes)?,
    })
}

/// The text of the match's `@name` and `@unit.name` captures, in file order joined by a
/// space; `None` when there are none.
fn name_in(found: &CapturedMatch, text: &str) -> Option<String> {
    let mut parts: Vec<(usize, &str)> = found
        .iter()
        .filter(|(capture, _)| capture == "name" || capture == "unit.name")
        .map(|(_, node)| {
            (
                node.start_byte(),
                node.utf8_text(text.as_bytes()).unwrap_or_default(),
            )
        })
        .collect();
    parts.sort();
    let words: Vec<&str> = parts.iter().map(|(_, part)| *part).collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// Whether a capture names a unit: `definition.<kind>` with a kind in [`UNIT_KINDS`], or
/// `unit.<anything>` but `unit.name`.
pub(crate) fn is_unit_capture(capture: &str) -> bool {
    match capture.strip_prefix("definition.") {
        Some(kind) => UNIT_KINDS.contains(&kind),
        None => capture.starts_with("unit.") && capture != "unit.name",
    }
}

/// The definitions with each run that partly overlaps another definition cut down to its last
/// node. Two nodes of one tree never partly overlap, so only a mistaken query (a unit capture on
/// nodes far apart, reaching into a neighbour) is cut; the last node is what one-node units
/// always were.
fn reduced_where_they_partly_overlap(found: Vec<FoundDefinition>) -> Vec<FoundDefinition> {
    let all: Vec<ByteRange> = found
        .iter()
        .map(|definition| definition.run.bytes())
        .collect();
    found
        .into_iter()
        .map(|definition| {
            let bytes = definition.run.bytes();
            match all.iter().any(|other| bytes.partly_overlaps(*other)) {
                true => FoundDefinition {
                    run: NodeRun::from(definition.run.last()),
                    ..definition
                },
                false => definition,
            }
        })
        .collect()
}

/// The definitions sorted by where they start, keeping only the first found for a run that
/// two queries (or two patterns) both captured.
fn one_per_run(mut definitions: Vec<FoundDefinition>) -> Vec<FoundDefinition> {
    definitions.sort_by_key(|definition| definition.run.bytes());
    definitions.dedup_by_key(|definition| definition.run.bytes());
    definitions
}

/// A definition widened over what belongs to it: its decorators, attributes, signature or doc
/// comment, as far as the language's `@function.outer` / `@class.outer` captures reach.
///
/// What every reader of a unit's span relies on, and what [`WholeDefinition::of`] guarantees:
///
/// - it holds the definition and ends where the definition ends;
/// - it is nested in or apart from every other definition: it holds another one entirely only
///   when the definition itself does, sits inside one that is wider still, or shares no byte
///   and no line with it. So a widening never reaches over the previous unit or out of the class
///   around it, never takes the class's own extent, and never starts on a line another unit ends
///   on: a widening never makes two units' spans cross. (Two definitions a person wrote on one
///   line still share it, as they always did.)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WholeDefinition {
    bytes: ByteRange,
    lines: Span,
}

impl WholeDefinition {
    /// The definition widened by the earliest-starting outer run that holds it, ends where it
    /// ends, and keeps the guarantees above; the definition itself when no outer run does.
    ///
    /// Example: for a Python method `@property` (line 10) `def ok(self):` (lines 11-12), the
    /// decorated definition is an outer that holds the `def` and ends where it ends: the whole is
    /// lines 10-12. An outer run that also took in the method before it would hold a definition
    /// the `def` does not, and is not chosen.
    fn of(definition: &NodeRun, all: &[FoundDefinition], outers: &[NodeRun]) -> WholeDefinition {
        let own = definition.bytes();
        // An outer as wide as another definition is that definition's extent (a class that
        // ends where its last method ends), never this one's. Apart means apart in lines too:
        // every reader of a span reads lines, and a doc comment written at the end of the
        // previous unit's last line would otherwise put the two units on one line, crossing.
        let fits = |outer: &NodeRun| {
            let (bytes, lines) = (outer.bytes(), outer.lines());
            bytes.contains(own)
                && bytes.end == own.end
                && all.iter().all(|other| {
                    let (other_bytes, other_lines) = (other.run.bytes(), other.run.lines());
                    own.contains(other_bytes)
                        || (other_bytes.contains(bytes) && other_bytes != bytes)
                        || (other_bytes.is_apart_from(bytes)
                            && (other_lines.end < lines.start || lines.end < other_lines.start))
                })
        };
        outers
            .iter()
            .filter(|outer| fits(outer))
            .min_by_key(|outer| outer.bytes().start)
            .map_or(
                WholeDefinition {
                    bytes: own,
                    lines: definition.lines(),
                },
                |outer| WholeDefinition {
                    bytes: outer.bytes(),
                    lines: outer.lines(),
                },
            )
    }

    /// Where the whole starts and ends, in bytes.
    pub fn bytes(&self) -> ByteRange {
        self.bytes
    }

    /// The whole's lines: the unit's `span`.
    pub fn lines(&self) -> Span {
        self.lines
    }
}

/// Turns each definition into a unit: its name qualified by the innermost unit around it, its
/// kind, its lines and its fingerprint.
fn named_units(definitions: &[CapturedDefinition], separator: &str, text: &str) -> Vec<Unit> {
    let spans: Vec<Span> = definitions
        .iter()
        .map(|definition| definition.whole.lines())
        .collect();
    definitions
        .iter()
        .zip(&spans)
        .enumerate()
        .map(|(i, (definition, span))| {
            let parent = innermost_parent(&spans, i).map(|p| &definitions[p]);
            let parent_kind = parent.map(|parent| kind_of(&parent.capture, None));
            let name = match parent {
                Some(parent) => format!("{}{separator}{}", parent.name, definition.name),
                None => definition.name.clone(),
            };
            Unit {
                name,
                kind: kind_of(&definition.capture, parent_kind),
                span: *span,
                definition: definition.definition.lines(),
                body: definition.body_lines(),
                fingerprint: fingerprint(text, *span),
            }
        })
        .collect()
}

/// The index of the innermost other span that contains span `i`: the one that starts last,
/// and of those the one that ends first. A span identical to `i`'s does not count.
fn innermost_parent(spans: &[Span], i: usize) -> Option<usize> {
    let me = spans[i];
    (0..spans.len())
        .filter(|&j| j != i && spans[j] != me && spans[j].contains(&me))
        .max_by_key(|&j| (spans[j].start, std::cmp::Reverse(spans[j].end)))
}

/// A unit's kind from its capture's last word; a function inside a class, impl or type is a
/// method.
fn kind_of(capture: &str, parent: Option<UnitKind>) -> UnitKind {
    let word = capture.split_once('.').map_or(capture, |(_, word)| word);
    match word {
        "function"
            if matches!(
                parent,
                Some(UnitKind::Class | UnitKind::Impl | UnitKind::Type)
            ) =>
        {
            UnitKind::Method
        }
        "function" => UnitKind::Function,
        "method" => UnitKind::Method,
        "class" => UnitKind::Class,
        "impl" => UnitKind::Impl,
        "struct" | "enum" | "trait" | "type" | "interface" | "union" => UnitKind::Type,
        other => UnitKind::Other(other.to_string()),
    }
}

/// Sorted by first line; of two units starting on one line, the longer (the outer) first.
fn in_file_order(mut units: Vec<Unit>) -> Vec<Unit> {
    units.sort_by_key(|unit| (unit.span.start, std::cmp::Reverse(unit.span.end)));
    units
}

/// The lines a node covers. A node ending at column 0 of a line really ends on the line
/// before (its last character is the newline).
///
/// Example: a line comment on line 1 that takes in its newline ends at column 0 of line 2;
/// its lines are 1–1. A one-line node that ends partway along line 1 is 1–1 too.
pub fn lines_of(node: &Node) -> Span {
    let (start, end) = (node.start_position(), node.end_position());
    let end_line = if end.column == 0 && end.row > start.row {
        end.row
    } else {
        end.row + 1
    };
    Span {
        start: start.row as u32 + 1,
        end: end_line as u32,
    }
}

/// The innermost unit holding the line (the shortest one), or `None` when the line is
/// outside every unit.
pub fn unit_at(units: &[Unit], line: u32) -> Option<&Unit> {
    units
        .iter()
        .filter(|unit| unit.span.holds(line))
        .min_by_key(|unit| unit.span.end - unit.span.start)
}
