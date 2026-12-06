//! `spellbook new <generator> [--set input=value]… [--plan] [--json]`: plans a generation,
//! shows it, and (without `--plan`) writes it.

use std::io::Write;

use anyhow::Result;
use serde_json::{Value, json};

use crate::adapters::generator_dir::project_model_conventions;
use crate::adapters::wiring::Wired;
use crate::domain::generator::InputKind;
use crate::domain::holes::Hole;
use crate::domain::inputs::{Given, InputStop};
use crate::domain::plan::{FileStatus, Plan, PlanStop, plan_stop_text};
use crate::ports::generators::Generators;
use crate::ports::workspace::write_refused_text;
use crate::usecases::apply_plan::{AppliedGeneration, ChangesLanded, apply_plan};
use crate::usecases::plan_generation::plan_generation;
use crate::usecases::sequence_places::{begun_after_apply, loaded_sequences, with_start_note};

use super::format::{columns, count, file_row, input_hint_text, notes_text};

/// What the person asked `new` for.
pub(super) struct NewRequest {
    pub(super) generator: String,
    pub(super) set: Vec<String>,
    pub(super) only_plan: bool,
    pub(super) json: bool,
}

/// Plans the generation, then prints it and writes it (or, with `--plan`, prints it with each
/// file's text and writes nothing). A stop (a missing input, a path refused, a file there
/// already) prints its sentence and exits 2, and nothing is written.
pub(super) fn new(
    wired: &Wired,
    request: &NewRequest,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32> {
    let plan = match planned(wired, request) {
        Ok(plan) => plan,
        Err(stop) => return print_stop(wired, &stop, request, out, err),
    };
    if request.only_plan {
        print_planned(&plan, request.json, out)?;
        return Ok(0);
    }
    let applied = apply_plan(&wired.apply_deps(), plan, ChangesLanded::NotYet)?;
    let code = print_applied(&applied, request.json, out, err)?;
    if !request.json {
        write!(out, "{}", begun_say_text(wired, &applied))?;
    }
    Ok(code)
}

/// The line that says what a start generator began (and a newline), or nothing.
fn begun_say_text(wired: &Wired, applied: &AppliedGeneration) -> String {
    let Ok(Some(conventions)) = project_model_conventions(&wired.project.root) else {
        return String::new();
    };
    let loaded = loaded_sequences(&wired.sequences);
    begun_after_apply(
        &loaded.iter().collect::<Vec<_>>(),
        applied,
        &wired.view,
        &wired.shapes,
        &conventions,
    )
    .map(|sentence| format!("{sentence}\n"))
    .unwrap_or_default()
}

fn planned(wired: &Wired, request: &NewRequest) -> Result<Plan, PlanStop> {
    let given = Given::from_pairs(&request.set)
        .map_err(|pair| PlanStop::Template(format!("--set {pair}: write it as INPUT=VALUE")))?;
    let generator = match wired.generators.named(&request.generator) {
        Some(Ok(generator)) => generator,
        Some(Err(problem)) => return Err(PlanStop::Generator(problem.to_string())),
        None => {
            return Err(PlanStop::Generator(format!(
                "no generator named {} (spellbook list shows them)",
                request.generator
            )));
        }
    };
    let plan = plan_generation(&wired.plan_deps(), &generator, &given)?;
    let loaded = loaded_sequences(&wired.sequences);
    Ok(with_start_note(plan, &loaded.iter().collect::<Vec<_>>()))
}

fn print_stop(
    wired: &Wired,
    stop: &PlanStop,
    request: &NewRequest,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32> {
    writeln!(err, "spellbook: {}", plan_stop_text(stop))?;
    if let PlanStop::Input(input_stop) = stop {
        if let Some(hint) = input_hint_text(input_stop, &wired.generators) {
            writeln!(err, "{hint}")?;
        }
        if let Some(format) = list_format_text(wired, &request.generator, input_stop) {
            writeln!(err, "{format}")?;
        }
    }
    if request.json {
        writeln!(out, "{}", stop_json(stop))?;
    }
    Ok(2)
}

/// How to write the list input a stop is about, so a typist learns the comma syntax the form
/// never shows; none when the input is not a list.
///
/// Example: `  Write each as name:kind[:target][:unique][?], separated by commas.`
fn list_format_text(wired: &Wired, generator: &str, stop: &InputStop) -> Option<String> {
    let input = stop.input()?;
    let generator = wired.generators.named(generator)?.ok()?;
    generator
        .inputs
        .iter()
        .find(|(name, _)| name == input)
        .and_then(|(_, input)| match &input.kind {
            InputKind::List { pattern, .. } => Some(format!("  {}", pattern.format_line())),
            _ => None,
        })
}

fn stop_json(stop: &PlanStop) -> Value {
    match stop {
        PlanStop::Input(input_stop) => json!({
            "stop": plan_stop_text(stop),
            "input": input_stop.input(),
            "choices": input_stop.choices(),
        }),
        _ => json!({ "stop": plan_stop_text(stop) }),
    }
}

fn print_planned(plan: &Plan, as_json: bool, out: &mut dyn Write) -> Result<()> {
    if as_json {
        let report = report_json(plan, false, &[], &skipped_paths(plan));
        writeln!(out, "{}", serde_json::to_string_pretty(&report)?)?;
        return Ok(());
    }
    write!(out, "{}", summary_text(plan, &plan_paths(plan)))?;
    for file in plan.new_files() {
        if let Some(binary) = &file.binary {
            write!(
                out,
                "\n--- {}\n(binary, {} bytes)\n",
                file.path,
                binary.0.len()
            )?;
            continue;
        }
        write!(out, "\n--- {}\n{}", file.path, file.text)?;
        if !file.text.ends_with('\n') && !file.text.is_empty() {
            writeln!(out)?;
        }
    }
    writeln!(out, "\n(a plan: nothing was written)")?;
    Ok(())
}

fn print_applied(
    applied: &AppliedGeneration,
    as_json: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32> {
    if as_json {
        let report = report_json(&applied.plan, true, &applied.written, &applied.skipped);
        writeln!(out, "{}", serde_json::to_string_pretty(&report)?)?;
    } else {
        write!(out, "{}", summary_text(&applied.plan, &applied.written))?;
    }
    match &applied.refused {
        None => Ok(0),
        Some((path, refused)) => {
            writeln!(
                err,
                "{}",
                refused_text(path, &write_refused_text(refused), &applied.written)
            )?;
            Ok(2)
        }
    }
}

fn refused_text(path: &str, why: &str, written: &[String]) -> String {
    let before = if written.is_empty() {
        "nothing was written".to_string()
    } else {
        format!("written before it: {}", written.join(", "))
    };
    format!(
        "spellbook: {path} was not written: {why}; {before}; the files after it were not written"
    )
}

/// The new files' paths: in a plan, the files that would be written.
fn plan_paths(plan: &Plan) -> Vec<String> {
    plan.new_files()
        .iter()
        .map(|file| file.path.clone())
        .collect()
}

fn skipped_paths(plan: &Plan) -> Vec<String> {
    plan.files
        .iter()
        .filter(|file| file.status == FileStatus::Skipped)
        .map(|file| file.path.clone())
        .collect()
}

/// The generation in a few lines: the files (`+` written, `~` changed, a region's rewrite
/// included, `=` left as they were), the holes to fill at their first place, what the inputs
/// filled, and the plan's notes.
///
/// Example:
/// ```text
/// command (2 files, 3 holes)
///   + src/bistro/booking/commands/cancel_table.py  (30 lines)
///   = src/bistro/booking/commands/__init__.py  (exists, skipped)
/// holes:
///   handle  src/bistro/booking/commands/cancel_table.py:30  block  its first case
/// (filled from the inputs: purpose "Cancel table.")
/// ```
fn summary_text(plan: &Plan, written: &[String]) -> String {
    let holes = plan.placeholder_holes();
    let changed = plan.changed_files().len();
    let mut text = if changed == 0 {
        format!(
            "{} ({}, {})\n",
            plan.generator,
            count(written.len(), "file", "files"),
            count(holes.len(), "hole", "holes")
        )
    } else {
        format!(
            "{} ({} new, {changed} changed, {})\n",
            plan.generator,
            written.len(),
            count(holes.len(), "hole", "holes")
        )
    };
    let file_rows: Vec<Vec<String>> = plan
        .files
        .iter()
        .filter(|file| file.status != FileStatus::New || written.contains(&file.path))
        .map(file_row)
        .collect();
    text.push_str(&columns("  ", &file_rows));
    if !holes.is_empty() {
        text.push_str("holes:\n");
        text.push_str(&columns(
            "  ",
            &holes.iter().map(|hole| hole_row(hole)).collect::<Vec<_>>(),
        ));
    }
    text.push_str(&derived_text(&plan.derived_holes()));
    text.push_str(&notes_text(plan));
    text
}

pub(super) fn hole_row(hole: &Hole) -> Vec<String> {
    let place = &hole.places[0];
    vec![
        hole.name.clone(),
        format!("{}:{}", place.file, place.line),
        hole.kind.clone(),
        hole.instruction.clone(),
    ]
}

fn derived_text(derived: &[&Hole]) -> String {
    if derived.is_empty() {
        return String::new();
    }
    let filled: Vec<String> = derived
        .iter()
        .map(|hole| format!("{} \"{}\"", hole.name, hole.places[0].text))
        .collect();
    format!("(filled from the inputs: {})\n", filled.join(", "))
}

/// What an agent reads: the plan, whether it was applied, the files written and skipped, and
/// the holes to fill.
fn report_json(plan: &Plan, applied: bool, written: &[String], skipped: &[String]) -> Value {
    json!({
        "plan": plan,
        "applied": applied,
        "written": written,
        "skipped": skipped,
        "holes": plan.placeholder_holes(),
    })
}
