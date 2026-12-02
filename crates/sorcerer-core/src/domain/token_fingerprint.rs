//! Token fingerprints: a name for a unit's code that no formatter changes.
//!
//! A unit's ordinary [`fingerprint`](crate::domain::fingerprint::fingerprint) reads its lines. It
//! survives reindenting and a call spread over several lines, but not a formatter joining lines
//! (`Router::new()` and `.route(…)` put on one line) or breaking a struct literal over several.
//! A token fingerprint reads only the unit's tokens, as the parser finds them, so any change a
//! formatter makes to spaces and line breaks keeps it, and so does a trailing comma added or
//! dropped before a closing bracket. Changing any token changes it, and so does editing a
//! comment or the text inside a string.
//!
//! The ordinary fingerprint stays the one verdicts and the baseline hold. This one says whether
//! code a generator wrote is still as it was written, formatting aside. [`same_tokens`] asks the
//! same of a whole file: whether a file spellbook owns is still what its template gives.

use std::collections::BTreeMap;
use std::ops::Range;

use tree_sitter::{Node, Tree};

use crate::Result;
use crate::domain::fingerprint::Fingerprint;
use crate::domain::fnv::fnv64_hex;
use crate::domain::language::Loaded;
use crate::domain::unit::{Span, Unit};

/// The token fingerprint of each unit of one file, by the unit's lines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TokenFingerprints {
    by_span: BTreeMap<Span, Fingerprint>,
}

impl TokenFingerprints {
    /// The token fingerprint of each of these units of the file's text. When the parser gives
    /// up on the text, there are none.
    ///
    /// Example: `let row = Row { form, errors };` and the same statement a formatter spread
    /// over four lines, `Row {`, `form,`, `errors,`, `};`, have the same token fingerprint.
    pub fn of_units(lang: &Loaded, text: &str, units: &[Unit]) -> Result<TokenFingerprints> {
        let Some(tree) = lang.parse(text)? else {
            return Ok(TokenFingerprints::default());
        };
        let tokens = tokens_of(&tree, text);
        let by_span = units
            .iter()
            .map(|unit| (unit.span, fingerprint_of_tokens(&tokens, unit.span)))
            .collect();
        Ok(TokenFingerprints { by_span })
    }

    /// The unit's token fingerprint; `None` for a unit these were not worked out for.
    pub fn of(&self, unit: &Unit) -> Option<Fingerprint> {
        self.by_span.get(&unit.span).copied()
    }
}

/// Whether two texts of one file are the same code, formatting aside: the same tokens in the
/// same order, where spaces, line breaks and a comma just before a closing bracket do not
/// count, and every other token, comment and string does; and the same parse tree, node kind by
/// node kind, so what the layout itself means is not set aside with it: in a language where
/// indentation nests code, a line moved out of its block is a difference, and so is `(1,)`
/// against `(1)` where those are two kinds of node. Line endings never count (both texts are
/// read with `\r\n` as `\n`). A file of no language, or a text the parser gives up on, is
/// compared as text with its line endings set aside.
///
/// Example: a rendered `Row { form, errors }` and the formatter's `Row {`, `form,`,
/// `errors,`, `}` on four lines are the same; `"a b"` and `"a  b"` in a string are not.
pub fn same_tokens(lang: Option<&Loaded>, one: &str, other: &str) -> Result<bool> {
    let Some(lang) = lang else {
        return Ok(same_text_but_line_endings(one, other));
    };
    let (one, other) = (one.replace("\r\n", "\n"), other.replace("\r\n", "\n"));
    match (lang.parse(&one)?, lang.parse(&other)?) {
        (Some(one_tree), Some(other_tree)) => Ok(one_tree.root_node().to_sexp()
            == other_tree.root_node().to_sexp()
            && token_texts(&tokens_of(&one_tree, &one))
                == token_texts(&tokens_of(&other_tree, &other))),
        _ => Ok(same_text_but_line_endings(&one, &other)),
    }
}

fn same_text_but_line_endings(one: &str, other: &str) -> bool {
    one.lines().eq(other.lines())
}

/// The tokens' texts, a comma just before a closing bracket left out.
fn token_texts<'a>(tokens: &[Token<'a>]) -> Vec<&'a str> {
    without_trailing_commas(tokens.iter().map(|token| token.text).collect())
}

/// One token of a file and the line it starts on, counted from 1.
struct Token<'a> {
    line: u32,
    text: &'a str,
}

/// Every token of the file in order: each leaf of the tree, and any text between two leaves
/// that is not blank (a grammar may leave the words of a string outside any node), trimmed.
fn tokens_of<'a>(tree: &Tree, text: &'a str) -> Vec<Token<'a>> {
    let lines = LineStarts::of(text);
    let leaves: Vec<Range<usize>> = leaves_of(tree).iter().map(Node::byte_range).collect();
    let gap_starts = std::iter::once(0).chain(leaves.iter().map(|leaf| leaf.end));
    let gap_ends = leaves
        .iter()
        .map(|leaf| leaf.start)
        .chain(std::iter::once(text.len()));
    let gaps = gap_starts
        .zip(gap_ends)
        .map(|(start, end)| words_in(text, start..end));
    let leaves_then_none = leaves
        .iter()
        .cloned()
        .map(Some)
        .chain(std::iter::once(None));
    gaps.zip(leaves_then_none)
        .flat_map(|(gap, leaf)| gap.into_iter().chain(leaf))
        .filter_map(|range| {
            Some(Token {
                line: lines.line_of(range.start),
                text: text.get(range)?,
            })
        })
        .collect()
}

/// The part of the range that is not blank at either end; `None` when all of it is blank.
fn words_in(text: &str, range: Range<usize>) -> Option<Range<usize>> {
    let gap = text.get(range.clone())?;
    let words = gap.trim();
    if words.is_empty() {
        return None;
    }
    let start = range.start + (gap.len() - gap.trim_start().len());
    Some(start..start + words.len())
}

/// Where each line of a text starts, in bytes, to find the line a byte is on.
struct LineStarts(Vec<usize>);

impl LineStarts {
    fn of(text: &str) -> LineStarts {
        let after_each_newline = text.match_indices('\n').map(|(at, _)| at + 1);
        LineStarts(std::iter::once(0).chain(after_each_newline).collect())
    }

    /// The line the byte is on, counted from 1.
    fn line_of(&self, byte: usize) -> u32 {
        u32::try_from(self.0.partition_point(|&start| start <= byte)).unwrap_or(u32::MAX)
    }
}

/// The tree's leaves that hold some text, in file order. A node the parser only says is missing
/// holds none.
fn leaves_of(tree: &Tree) -> Vec<Node<'_>> {
    let mut cursor = tree.walk();
    let mut leaves = Vec::new();
    loop {
        let node = cursor.node();
        if node.child_count() == 0 {
            if node.end_byte() > node.start_byte() {
                leaves.push(node);
            }
        } else if cursor.goto_first_child() {
            continue;
        }
        // climb to the next node to the right; past the last one, every leaf is in
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return leaves;
            }
        }
    }
}

/// The fingerprint of the tokens starting on the span's lines: each token's text, a comma just
/// before a closing bracket left out, joined by one space and hashed the way an ordinary
/// fingerprint is.
fn fingerprint_of_tokens(tokens: &[Token], span: Span) -> Fingerprint {
    let in_span: Vec<&str> = tokens
        .iter()
        .filter(|token| span.holds(token.line))
        .map(|token| token.text)
        .collect();
    let kept = without_trailing_commas(in_span);
    let hex = fnv64_hex(kept.join(" ").as_bytes());
    Fingerprint::parse(&hex[..7]).expect("hex digits")
}

/// The tokens with each comma just before a closing bracket left out.
fn without_trailing_commas(tokens: Vec<&str>) -> Vec<&str> {
    tokens
        .iter()
        .enumerate()
        .filter(|(at, token)| {
            !(**token == "," && tokens.get(at + 1).is_some_and(|next| closes(next)))
        })
        .map(|(_, token)| *token)
        .collect()
}

fn closes(token: &str) -> bool {
    matches!(token, ")" | "]" | "}")
}
