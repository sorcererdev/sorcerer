//! `spellbook tables <root> [--set tables=…] [--json]`: the tables the project's tables input
//! lays out for an aggregate, as the form shows them, for the person and for a pack's CI.

use std::io::Write;

use anyhow::Result;

use super::arguments::TablesArgs;
use crate::adapters::wiring::Wired;
use crate::domain::generator::{Generator, InputKind};
use crate::domain::inputs::{Given, input_stop_text};
use crate::domain::proposed_tables::{RecordSeen, record_not_used_text};
use crate::domain::table_layout_text::tables_text;
use crate::ports::generators::Generators;
use crate::usecases::propose_tables::{TablesAsked, aggregate_of, propose_tables, record_seen};

/// Lays out the root's tables as the first generator with a tables input would, with the
/// record's changes and the given ones, and prints the screen and the record's line (or, with
/// `--json`, the datum a template reads). Exit 0 when the tables are laid out, 1 for a stop (the
/// sentence on the error stream), 2 when no generator lays out tables (which also covers a
/// project without `model.toml` or its `[tables]`: such a generator does not load, and each
/// generator that did not load is named under the sentence with its problem).
///
/// Example: `spellbook tables Workout --set tables=Workout.entries.sets.weight=table` prints
/// `weights` below `sets`.
pub(super) fn tables(
    wired: &Wired,
    asked: &TablesArgs,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32> {
    let Some((generator, input, of)) = generator_laying_out_tables(wired) else {
        writeln!(err, "{}", no_tables_generator_text())?;
        for problem in wired.generators.all().into_iter().filter_map(Result::err) {
            writeln!(err, "  {problem}")?;
        }
        return Ok(2);
    };
    let given = Given::from_pairs(&asked.set)
        .map_err(|pair| anyhow::anyhow!("--set {pair}: write INPUT=VALUE"))?;
    let tables_asked = TablesAsked {
        input: &input,
        changes: given.get(&input).unwrap_or_default(),
        root_input: &of,
        root: &asked.root,
    };
    let sources = wired.input_sources();
    let proposed = match propose_tables(&sources, &generator, &tables_asked) {
        Ok(proposed) => proposed,
        Err(stop) => {
            writeln!(err, "{}", input_stop_text(&stop))?;
            return Ok(1);
        }
    };
    if asked.json {
        writeln!(out, "{:#}", proposed.layout.json())?;
        return Ok(0);
    }
    for line in tables_text(&proposed.layout) {
        writeln!(out, "{line}")?;
    }
    // The tables were laid out, so the aggregate is read.
    if let Ok(aggregate) = aggregate_of(&sources, &generator, &tables_asked) {
        writeln!(
            out,
            "\n{}",
            record_line_text(&record_seen(&sources, aggregate), &proposed.dropped)
        )?;
    }
    Ok(0)
}

/// The first generator (by id) with a tables input, that input's name and its `of`.
fn generator_laying_out_tables(wired: &Wired) -> Option<(Generator, String, String)> {
    wired
        .generators
        .all()
        .into_iter()
        .flatten()
        .find_map(|generator| {
            let (name, of) =
                generator
                    .inputs
                    .iter()
                    .find_map(|(name, input)| match &input.kind {
                        InputKind::Tables { of } => Some((name.clone(), of.clone())),
                        _ => None,
                    })?;
            Some((generator, name, of))
        })
}

fn no_tables_generator_text() -> String {
    "no generator lays out tables here (a generator with a tables input, which needs model.toml \
     and its [tables])"
        .into()
}

/// `record: .sorcerer/spellbook/records/workouts.workout.toml · current`; for a stale or broken
/// record, why it was left aside; then the record's changes no row takes any more
/// (` · from the record, dropped: Workout.entries.sets.weight#table=set_weights`).
fn record_line_text(seen: &RecordSeen, dropped: &[String]) -> String {
    let age = match (seen, record_not_used_text(seen)) {
        (RecordSeen::None { .. }, _) => "none yet".to_string(),
        (_, Some(why)) => format!("{} · {why}", seen.age_word()),
        (_, None) => seen.age_word().to_string(),
    };
    let dropped = match dropped {
        [] => String::new(),
        pairs => format!(" · from the record, dropped: {}", pairs.join(", ")),
    };
    format!("record: {} · {age}{dropped}", seen.path())
}
