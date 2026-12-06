//! `spellbook status [ROOT] [--json]`: where a root stands, as the editor's status buffer shows
//! it: its steps in every sequence, the holes under each, and every other root's progress.

use std::io::Write;

use anyhow::Result;

use super::arguments::StatusArgs;
use crate::adapters::wiring::Wired;
use crate::domain::step_status::{Trusted, status_text};
use crate::ports::sequences::Sequences;
use crate::usecases::root_status::{IfNoRootInFile, StatusAsked, root_status};

/// Prints the status of the root named (the one worked on last when none is), drawn as the
/// buffer draws it, or with `--json` as the editor's server replies it. Exit 0 when printed; 1
/// when printed with a problem (a record or a sequence that does not read, a file that is not
/// an aggregate); 2 for an unknown root, or a model that does not read.
///
/// Example: `spellbook status Workout` prints `workouts · Workout   2 of 4 steps done`, the
/// steps, then `◐ workouts · Routine  0 of 4 · step 1: check not run`.
pub(super) fn status(
    wired: &Wired,
    asked: &StatusArgs,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32> {
    let sources = wired.input_sources();
    let deps = wired.status_deps(&sources);
    let asked_for = StatusAsked {
        root: asked.root.clone(),
        file: None,
        if_no_root_in_file: IfNoRootInFile::ShowAnother,
    };
    let status = match root_status(&deps, &wired.sequences.all(), &asked_for, Trusted::Yes) {
        Ok(status) => status,
        Err(sentence) => {
            writeln!(err, "{sentence}")?;
            return Ok(2);
        }
    };
    match asked.json {
        true => writeln!(out, "{:#}", serde_json::to_value(&status)?)?,
        false => {
            for line in status_text(&status) {
                writeln!(out, "{line}")?;
            }
        }
    }
    Ok(match status.problem {
        None => 0,
        Some(_) => 1,
    })
}
