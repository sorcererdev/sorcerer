//! `spellbook holes [FILE…] [--json]`: the holes still open.

use std::io::Write;
use std::path::PathBuf;

use anyhow::Result;

use crate::adapters::wiring::Wired;
use crate::domain::record::OpenHole;
use crate::usecases::open_holes::open_holes;

use super::format::{columns, count};

/// Prints a row per open hole place (`name  file:line  kind  instruction`), with the guide it
/// names on the line under it, then how many.
pub(super) fn holes(
    wired: &Wired,
    files: &[PathBuf],
    as_json: bool,
    out: &mut dyn Write,
) -> Result<i32> {
    let only = (!files.is_empty()).then_some(files);
    let open = open_holes(&wired.holes_deps(), only)?;
    if as_json {
        writeln!(out, "{}", serde_json::to_string_pretty(&open)?)?;
        return Ok(0);
    }
    let rows = columns("", &open.iter().map(hole_row).collect::<Vec<_>>());
    for (row, hole) in rows.lines().zip(&open) {
        writeln!(out, "{row}")?;
        if let Some(guide) = &hole.guide {
            writeln!(out, "{}", guide_line(row, guide))?;
        }
    }
    writeln!(out, "{}", count(open.len(), "open hole", "open holes"))?;
    Ok(0)
}

/// `guide: <path>`, under the row's second column.
fn guide_line(row: &str, guide: &str) -> String {
    let name_width = row.find("  ").map_or(0, |at| at + 2);
    let under = row[name_width..]
        .find(|c: char| c != ' ')
        .map_or(name_width, |at| name_width + at);
    format!("{}guide: {guide}", " ".repeat(under))
}

/// One hole's cells, each on one line (a line break would split the row from its guide line).
fn hole_row(hole: &OpenHole) -> Vec<String> {
    [
        hole.name.clone(),
        format!("{}:{}", hole.file, hole.line),
        hole.kind.clone(),
        hole.instruction.clone(),
    ]
    .map(|cell| cell.replace(['\r', '\n'], " "))
    .to_vec()
}
