//! `spellbook model [NAME|FILE] [--json]`: the aggregates spellbook reads from the code, or what
//! it read of one.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde_json::json;
use sorcerer_core::domain::project::Project;

use crate::adapters::generator_dir::{project_model_conventions, project_tables};
use crate::adapters::wiring::Wired;
use crate::domain::aggregate::{Aggregate, NotAnAggregate};
use crate::domain::aggregate_text::{
    no_model_toml_text, not_an_aggregate_text, read_back_with_problems,
};
use crate::usecases::find_aggregates::name_stop_text;
use crate::usecases::find_aggregates::{FoundAggregates, find_aggregates};

use super::file_arguments::relative_to_root;

/// What `spellbook model` was asked about.
pub(super) enum Asked {
    /// Nothing: every aggregate found.
    Everything,
    /// An aggregate by name, `Workout` or `workouts::Workout`.
    Name(String),
    /// The file at this project-relative path.
    File(PathBuf),
}

/// The argument as what it names: text holding a `/`, a `\` or a `.` is a file (a root's name
/// never holds one), made relative to the project's root; any other text is a name.
///
/// Example: `Workout` is a name; `./src/features/workouts/domain/workout.rs` is the file
/// `src/features/workouts/domain/workout.rs`.
pub(super) fn asked_for(project: &Project, cwd: &Path, argument: Option<String>) -> Result<Asked> {
    Ok(match argument {
        None => Asked::Everything,
        Some(text) if text.contains(['/', '\\', '.']) => {
            Asked::File(relative_to_root(project, cwd, &[PathBuf::from(text)])?.remove(0))
        }
        Some(name) => Asked::Name(name),
    })
}

/// Prints the list of aggregates, or one aggregate's screen (then `problems:` when there are
/// any), or the sentence that says why the name or file gives none. Exit 0 when something was
/// read, 1 for an unknown or ambiguous name or a file that is not an aggregate, 2 when the
/// project has no `model.toml`.
pub(super) fn model(
    wired: &Wired,
    asked: &Asked,
    as_json: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32> {
    let root = &wired.project.root;
    let Some(conventions) = project_model_conventions(root).map_err(anyhow::Error::msg)? else {
        writeln!(err, "{}", no_model_toml_text())?;
        return Ok(2);
    };
    let tables = project_tables(root).map_err(anyhow::Error::msg)?;
    let found = find_aggregates(&wired.view, &wired.shapes, &conventions, &tables)?;
    match asked {
        Asked::Everything => print_list(&found, as_json, out),
        Asked::Name(name) => match found.named(name) {
            Ok(aggregate) => print_aggregate(aggregate, as_json, out),
            Err(stop) => stop_with(&name_stop_text(&stop), err),
        },
        Asked::File(path) => match found.at_path(path) {
            Ok(aggregate) => print_aggregate(aggregate, as_json, out),
            Err(why) => stop_with(&file_stop_text(path, &why), err),
        },
    }
}

fn print_list(found: &FoundAggregates, as_json: bool, out: &mut dyn Write) -> Result<i32> {
    if as_json {
        let rows: Vec<_> = found.aggregates().iter().map(|a| a.json()).collect();
        writeln!(
            out,
            "{}",
            serde_json::to_string_pretty(&json!({ "aggregates": rows }))?
        )?;
        return Ok(0);
    }
    for line in list_text(found) {
        writeln!(out, "{line}")?;
    }
    Ok(0)
}

fn print_aggregate(aggregate: &Aggregate, as_json: bool, out: &mut dyn Write) -> Result<i32> {
    if as_json {
        writeln!(out, "{}", serde_json::to_string_pretty(&aggregate.json())?)?;
        return Ok(0);
    }
    for line in read_back_with_problems(aggregate) {
        writeln!(out, "{line}")?;
    }
    Ok(0)
}

fn stop_with(sentence: &str, err: &mut dyn Write) -> Result<i32> {
    writeln!(err, "{sentence}")?;
    Ok(1)
}

/// The list: a line per aggregate, then `not aggregates:` and a line per matched file that is
/// not one. A project with none says so.
///
/// Example:
/// ```text
/// exercises · Exercise   src/features/exercises/domain/exercise.rs
/// workouts · Workout     src/features/workouts/domain/workout.rs
///
/// not aggregates:
///   src/features/workouts/domain/plan.rs   holds two roots, A and B: keep one aggregate per file
/// ```
fn list_text(found: &FoundAggregates) -> Vec<String> {
    let aggregates = found.aggregates();
    let labels: Vec<String> = aggregates.iter().map(|a| label_of(a)).collect();
    let width = labels
        .iter()
        .map(|label| label.chars().count())
        .max()
        .unwrap_or(0);
    let mut lines: Vec<String> = match aggregates.is_empty() {
        true => vec!["no aggregates found under the roots in model.toml".to_string()],
        false => aggregates
            .iter()
            .zip(&labels)
            .map(|(a, label)| {
                let pad = " ".repeat(width - label.chars().count());
                format!("{label}{pad}   {}", a.file.display())
            })
            .collect(),
    };
    let not = found.not_aggregates();
    if !not.is_empty() {
        lines.push(String::new());
        lines.push("not aggregates:".to_string());
        lines.extend(
            not.iter().map(|(path, why)| {
                format!("  {}   {}", path.display(), not_an_aggregate_text(why))
            }),
        );
    }
    lines
}

/// `workouts · Workout`, or just the name when the roots pattern has no feature.
fn label_of(aggregate: &Aggregate) -> String {
    match aggregate.feature.is_empty() {
        true => aggregate.name.clone(),
        false => format!("{} · {}", aggregate.feature, aggregate.name),
    }
}

/// Why the file is not read as an aggregate, led by its path.
///
/// Example: `src/features/workouts/domain/plan.rs: holds two roots, A and B: keep one aggregate
/// per file`.
fn file_stop_text(path: &Path, why: &NotAnAggregate) -> String {
    format!("{}: {}", path.display(), not_an_aggregate_text(why))
}
