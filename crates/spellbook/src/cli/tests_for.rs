//! `spellbook tests-for FILE[:LINE] [--json]`: where a file's tests are, or the tests for the
//! unit at a line; given a test, the code it tests. One `path:line  label` line a place; a file
//! not there yet is printed as `path:1  (not there yet)`, for an editor to open as a new buffer.

use std::io::Write;
use std::path::Path;

use anyhow::Result;
use serde_json::json;
use sorcerer_core::adapters::project_tests::ProjectTests;
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::domain::project_tests::tests_for_place::Jump;

use crate::adapters::wiring::Wired;

/// Prints the places; 2 when the file has no pair (the sentence on standard error).
pub(super) fn tests_for(
    wired: &Wired,
    file: &Path,
    line: Option<u32>,
    json: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32> {
    let tests = ProjectTests::new(wired.project.clone(), wired.view.cache().clone());
    let jump = match tests.jump(file, line) {
        Ok(jump) => jump,
        Err(sentence) => {
            writeln!(err, "spellbook: {sentence}")?;
            return Ok(2);
        }
    };
    match json {
        true => writeln!(out, "{}", serde_json::to_string_pretty(&jump_json(&jump))?)?,
        false => {
            for line in place_lines(&jump) {
                writeln!(out, "{line}")?;
            }
        }
    }
    Ok(0)
}

/// `{ "places": [{ "path", "line", "label" }] }`, or `{ "places": [], "missing": path }`.
fn jump_json(jump: &Jump) -> serde_json::Value {
    match jump {
        Jump::Places(places) => json!({ "places": places }),
        Jump::Missing { path } => json!({ "places": [], "missing": forward_slashes(path) }),
    }
}

// The places' text.

fn place_lines(jump: &Jump) -> Vec<String> {
    match jump {
        Jump::Places(places) => places
            .iter()
            .map(|place| {
                format!(
                    "{}:{}  {}",
                    forward_slashes(&place.path),
                    place.line,
                    place.label
                )
            })
            .collect(),
        Jump::Missing { path } => vec![format!("{}:1  (not there yet)", forward_slashes(path))],
    }
}
