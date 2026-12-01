//! A template rendered: loops and branches expanded, values filled (with their filters), holes
//! `[holes.X]` derives filled from the inputs, and every other hole replaced by its kind's
//! placeholder, each hole's line remembered.

use std::collections::BTreeMap;
use std::ops::Range;

use sorcerer_core::domain::template_blocks::{Expanded, expand, parse_body};
use sorcerer_core::domain::templates::fill;

use crate::domain::generator::HoleSource;
use crate::domain::hole_values::{NOT_IN_AN_INSTRUCTION, holes_filled, is_plain_instruction};
use crate::domain::holes::{HoleAt, HoleOrigin};
use crate::domain::inputs::Values;

/// A template's text once rendered, and where each hole landed (line from 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    pub text: String,
    pub holes: Vec<HoleAt>,
}

/// Renders a template body: the values inside its hole tags filled first (see
/// `hole_values`), its loops and branches expanded against the values (see [`expand`]), then
/// each hole filled. `[holes.X]` is looked up by the hole's name as written. A hole `holes` derives is filled from its value template;
/// any other is replaced by `placeholder_of(kind, name, instruction)`, which sits where the hole
/// sat, so a block placeholder keeps the indentation the template gave the hole. A hole whose
/// `[holes.X]` names a guide ends its instruction with ` (guide: <path>)`, so whoever fills it
/// finds the guide from the placeholder's own line.
///
/// Example: `    {= ? handle: block | its first case =}` with a placeholder of
/// `fail("hole handle: its first case")` renders as `    fail("hole handle: its first case")`,
/// and the hole is remembered at that line. With `guide = "handling"` it renders as
/// `    fail("hole handle: its first case (guide: .sorcerer/…/guidance/handling.md)")`.
pub fn render(
    template: &str,
    values: &Values,
    holes: &BTreeMap<String, HoleSource>,
    placeholder_of: &dyn Fn(&str, &str, &str) -> Result<String, String>,
) -> Result<Rendered, String> {
    let bindings = values.bindings();
    let filled = holes_filled(template, &bindings)?;
    let template = filled.text.as_str();
    let nodes = parse_body(template)?;
    let expanded = expand(&nodes, &bindings, template)?;
    let pairs = values.pairs();
    let mut writing = Writing::default();
    for part in expanded {
        match part {
            Expanded::Text(plain) => writing.text.push_str(&plain),
            Expanded::Hole {
                name,
                kind,
                instruction,
            } => {
                refuse_an_instruction_that_is_not_plain(name, instruction)?;
                let source_of = holes.get(filled.written_name(name));
                let guide = guide_of(source_of);
                let (filled, source) = match source_of {
                    Some(HoleSource::Derived { value }) => {
                        (fill(value, &pairs)?, HoleOrigin::Derived)
                    }
                    Some(HoleSource::Filled { .. }) | None => (
                        placeholder_of(kind, name, &with_guide(instruction, guide))?,
                        HoleOrigin::Placeholder,
                    ),
                };
                let hole = PlacedHole {
                    name,
                    kind,
                    instruction,
                    source,
                    guide,
                };
                writing.place_hole(&hole, &filled);
            }
        }
    }
    Ok(writing.finished())
}

/// A filled instruction goes inside the placeholder's string, so its values must keep it plain
/// (see [`is_plain_instruction`]).
fn refuse_an_instruction_that_is_not_plain(name: &str, instruction: &str) -> Result<(), String> {
    match is_plain_instruction(instruction) {
        true => Ok(()),
        false => Err(format!(
            "the hole {name}'s instruction, once filled, is not plain ({NOT_IN_AN_INSTRUCTION}): \
             {instruction}"
        )),
    }
}

/// The path of the guide a hole's `[holes.X]` names, when it names one.
fn guide_of(source: Option<&HoleSource>) -> Option<&str> {
    match source {
        Some(HoleSource::Filled { guide: Some(guide) }) => Some(guide.path.as_str()),
        _ => None,
    }
}

/// The instruction a placeholder carries: the template's, then the guide's path when there is
/// one (`its first case (guide: guidance/handling.md)`).
fn with_guide(instruction: &str, guide: Option<&str>) -> String {
    match guide {
        Some(path) => format!("{instruction} (guide: {path})"),
        None => instruction.to_string(),
    }
}

/// One hole as the template wrote it, and how it is filled.
struct PlacedHole<'h> {
    name: &'h str,
    kind: &'h str,
    instruction: &'h str,
    source: HoleOrigin,
    guide: Option<&'h str>,
}

/// The text written so far, the holes placed in it and where each sits.
#[derive(Default)]
struct Writing {
    text: String,
    holes: Vec<HoleAt>,
    spans: Vec<Range<usize>>,
}

impl Writing {
    /// Writes a hole's filling and remembers the hole: its line and what comes before it.
    fn place_hole(&mut self, hole: &PlacedHole<'_>, filled: &str) {
        let before = self.text.rsplit('\n').next().unwrap_or("");
        let edge_before = before.chars().rev().find(|c| !c.is_whitespace());
        self.holes.push(HoleAt {
            name: hole.name.into(),
            kind: hole.kind.into(),
            instruction: hole.instruction.into(),
            source: hole.source,
            guide: hole.guide.map(str::to_string),
            line: line_after(&self.text),
            text: filled.to_string(),
            edges: edge_before.map(String::from).unwrap_or_else(|| "\n".into()),
            frame: Vec::new(),
        });
        let start = self.text.len();
        self.text.push_str(filled);
        self.spans.push(start..self.text.len());
    }

    /// The rendered text, each hole given what follows it and the pieces of its line.
    fn finished(self) -> Rendered {
        let Writing {
            text,
            mut holes,
            spans,
        } = self;
        for (hole, span) in holes.iter_mut().zip(&spans) {
            let rest = text[span.end..].split('\n').next().unwrap_or("");
            hole.edges
                .push(rest.chars().find(|c| !c.is_whitespace()).unwrap_or('\n'));
            hole.frame = line_frame(&text, span, &spans);
        }
        Rendered { text, holes }
    }
}

/// The pieces of the hole's line around the holes on that line, spaces left out.
///
/// Example: the line `fn f(a: X) -> Result<(), E>;` with holes at `X` and `()` gives, for the
/// second, `["fnf(a:", ")->Result<", ",E>;"]`.
fn line_frame(text: &str, hole: &Range<usize>, spans: &[Range<usize>]) -> Vec<String> {
    let start = text[..hole.start].rfind('\n').map_or(0, |at| at + 1);
    let end = text[hole.end..]
        .find('\n')
        .map_or(text.len(), |at| hole.end + at);
    let mut pieces = Vec::new();
    let mut from = start;
    for other in spans.iter().filter(|s| s.start >= start && s.end <= end) {
        pieces.push(text[from..other.start].to_string());
        from = other.end;
    }
    pieces.push(text[from..end].to_string());
    pieces
        .into_iter()
        .map(|piece| piece.split_whitespace().collect::<String>())
        .filter(|piece| !piece.is_empty())
        .collect()
}

/// The line (from 1) the next character written after this text lands on.
fn line_after(text: &str) -> u32 {
    u32::try_from(text.matches('\n').count()).unwrap_or(u32::MAX - 1) + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values() -> Values {
        Values::of_inputs(vec![("command".into(), "cancel_table".into())])
    }

    fn placeholder(kind: &str, name: &str, instruction: &str) -> Result<String, String> {
        Ok(match kind {
            "ident" => format!("todo_{name}"),
            _ => format!("fail(\"hole {name}: {instruction}\")"),
        })
    }

    fn derived() -> BTreeMap<String, HoleSource> {
        BTreeMap::from([(
            "purpose".to_string(),
            HoleSource::Derived {
                value: "{= command|sentence =}.".into(),
            },
        )])
    }

    #[test]
    fn values_and_filters_render() {
        let rendered = render(
            "class {= command|pascal =}: {= command =}",
            &values(),
            &derived(),
            &placeholder,
        )
        .unwrap();
        assert_eq!(rendered.text, "class CancelTable: cancel_table");
        assert!(rendered.holes.is_empty());
    }

    #[test]
    fn a_derived_hole_is_filled_from_the_inputs() {
        let rendered = render(
            "\"{= ? purpose: text | what it does =}\"",
            &values(),
            &derived(),
            &placeholder,
        )
        .unwrap();
        assert_eq!(rendered.text, "\"Cancel table.\"");
        assert_eq!(rendered.holes[0].source, HoleOrigin::Derived);
    }

    #[test]
    fn a_placeholder_carries_name_and_instruction() {
        let rendered = render(
            "{= ? handle: block | its first case =}",
            &values(),
            &derived(),
            &placeholder,
        )
        .unwrap();
        assert_eq!(rendered.text, "fail(\"hole handle: its first case\")");
        assert_eq!(rendered.holes[0].source, HoleOrigin::Placeholder);
        assert_eq!(rendered.holes[0].instruction, "its first case");
    }

    #[test]
    fn the_hole_line_is_where_the_placeholder_lands() {
        let template = "\"{= ? purpose: text | x =}\"\n\na\nb {= ? field: ident | y =}\n";
        let rendered = render(template, &values(), &derived(), &placeholder).unwrap();
        assert_eq!(rendered.holes[0].line, 1);
        assert_eq!(rendered.holes[1].line, 4);
        assert_eq!(rendered.text.lines().nth(3), Some("b todo_field"));
    }

    #[test]
    fn a_block_hole_keeps_its_indentation() {
        let template = "def f():\n        {= ? handle: block | x =}\n";
        let rendered = render(template, &values(), &derived(), &placeholder).unwrap();
        assert_eq!(
            rendered.text,
            "def f():\n        fail(\"hole handle: x\")\n"
        );
        assert_eq!(rendered.holes[0].line, 2);
    }

    #[test]
    fn a_hole_remembers_the_pieces_of_its_line_around_the_holes_on_it() {
        let rendered = render(
            "fn {= ? name: ident | the name =}(x: u8) -> Result<{= ? out: ident | what =}, E>;\nother\n",
            &values(),
            &derived(),
            &placeholder,
        )
        .unwrap();
        assert_eq!(rendered.holes[1].frame, ["fn", "(x:u8)->Result<", ",E>;"]);
    }
}
