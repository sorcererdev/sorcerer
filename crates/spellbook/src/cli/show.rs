//! `spellbook show <generator>`: everything about one generator, with its inputs' choices now;
//! with `--form`, the form an editor's generator window draws for it (`describe_form`), as
//! aligned text: a pack author's look at the form without an editor.

use std::io::Write;

use anyhow::Result;
use sorcerer_core::domain::template_blocks::{Node, holes_in, parse_body};

use crate::adapters::wiring::Wired;
use crate::cli::arguments::ShowArgs;
use crate::domain::generator::{
    Edit, EditBody, FileOwner, Generator, HoleSource, InputKind, OnExists, OnMissing,
};
use crate::domain::hole_values::holes_stood_in;
use crate::domain::inputs::{Given, input_stop_text};
use crate::domain::list_items::Choice;
use crate::ports::generators::Generators;
use crate::usecases::choices_for::choices_for;
use crate::usecases::describe_form::{
    Control, FormDescription, FormInput, FormPart, FormPick, PartControl, describe_form,
};

use super::format::columns;

/// Prints the generator's description, its inputs (with the choices the project offers now),
/// the files it creates, its holes and its examples; or its form (see [`show_form`]).
pub(super) fn show(
    wired: &Wired,
    args: ShowArgs,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32> {
    let generator = match generator_or_why(wired, &args.generator) {
        Ok(generator) => generator,
        Err(sentence) => {
            writeln!(err, "spellbook: {sentence}")?;
            return Ok(2);
        }
    };
    if args.form {
        show_form(wired, &generator, &args.set, out, err)
    } else {
        show_generator(wired, &generator, out)
    }
}

/// The generator's description, inputs, files, holes and examples.
fn show_generator(wired: &Wired, generator: &Generator, out: &mut dyn Write) -> Result<i32> {
    write!(out, "{}", header_text(generator))?;
    write!(
        out,
        "inputs:\n{}",
        columns("  ", &input_rows(wired, generator))
    )?;
    write!(out, "creates:\n{}", columns("  ", &edit_rows(generator)))?;
    write!(out, "holes:\n{}", columns("  ", &hole_rows(generator)))?;
    if !generator.examples.is_empty() {
        writeln!(out, "examples:")?;
        for example in &generator.examples {
            writeln!(out, "  {example}")?;
        }
    }
    Ok(0)
}

/// Prints the form an editor draws for the generator with these inputs given (`name=value`):
/// a row per input (label, control, value, and its choices or what its default follows), each
/// input's help, then the problems the plan would stop with.
///
/// Example: `spellbook show crud --form --set model=task` shows `Plural  text  tasks  follows
/// model`.
fn show_form(
    wired: &Wired,
    generator: &Generator,
    set: &[String],
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32> {
    let Ok(given) = Given::from_pairs(set) else {
        writeln!(err, "spellbook: give each input as --set NAME=VALUE")?;
        return Ok(2);
    };
    let given = given.with_project_folder(&wired.project.root);
    let form = describe_form(&wired.input_sources(), generator, &given, None);
    write!(out, "{}", form_text(generator, &form))?;
    Ok(0)
}

/// The generator by its id, or the sentence saying why there is none.
fn generator_or_why(wired: &Wired, id: &str) -> std::result::Result<Generator, String> {
    match wired.generators.named(id) {
        Some(Ok(generator)) => Ok(generator),
        Some(Err(problem)) => Err(problem.to_string()),
        None => Err(format!(
            "no generator named {id} (spellbook list shows them)"
        )),
    }
}

/// The form as text.
///
/// Example:
///
/// ```text
/// shape (python): Shape, the form
///   Feature  menu  (empty)  accounts, billing, or a new name
///   Plural   text  tasks    follows model
/// help:
///   Feature  The feature it belongs to
///   Fields   The columns
/// format:
///   Fields  Write each as name:kind[?], separated by commas.
/// problems:
///   Feature is missing
/// ```
fn form_text(generator: &Generator, form: &FormDescription) -> String {
    let rows: Vec<Vec<String>> = form.inputs.iter().map(form_row).collect();
    let help: Vec<Vec<String>> = form
        .inputs
        .iter()
        .map(|input| vec![input.label.clone(), input.help.clone()])
        .collect();
    let formats: Vec<Vec<String>> = form.inputs.iter().filter_map(format_row).collect();
    let problems: String = form
        .inputs
        .iter()
        .filter_map(|input| input.problem.as_ref())
        .map(|problem| format!("  {problem}\n"))
        .collect();
    let mut text = format!(
        "{} ({}): {}, the form\n{}help:\n{}",
        generator.id,
        generator.language,
        generator.name,
        columns("  ", &rows),
        columns("  ", &help)
    );
    if !formats.is_empty() {
        text.push_str(&format!("format:\n{}", columns("  ", &formats)));
    }
    if !problems.is_empty() {
        text.push_str(&format!("problems:\n{problems}"));
    }
    text
}

/// One input as a row: its label, its control, its value (`(empty)` for none), then what it may
/// be.
fn form_row(input: &FormInput) -> Vec<String> {
    let (control, detail) = match &input.control {
        Control::Text => ("text", default_text(input)),
        Control::Menu {
            choices,
            allow_new,
            new,
        } => ("menu", menu_text(choices, *allow_new, *new)),
        Control::Rows { parts, .. } => ("rows", parts_text(parts)),
        Control::Tables(_) => (
            "tables",
            "changes as address=value (spellbook tables)".into(),
        ),
        Control::Picks { items } => ("picks", picks_text(items)),
    };
    let value = if input.value.is_empty() {
        "(empty)".to_string()
    } else {
        input.value.clone()
    };
    vec![input.label.clone(), control.to_string(), value, detail]
}

/// A list input's label and format line (how to write its value); none for another input.
fn format_row(input: &FormInput) -> Option<Vec<String>> {
    match &input.control {
        Control::Rows { format, .. } => Some(vec![input.label.clone(), format.clone()]),
        _ => None,
    }
}

/// `add_entry (new), log_set (made)`: each tick box with its state.
fn picks_text(items: &[FormPick]) -> String {
    items
        .iter()
        .map(|item| format!("{} ({})", item.name, item.state))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `follows model` for a default that reads other inputs; nothing otherwise.
fn default_text(input: &FormInput) -> String {
    if input.default_uses.is_empty() {
        String::new()
    } else {
        format!("follows {}", input.default_uses.join(", "))
    }
}

/// `accounts, billing, or a new name`, after `new · will be created ·` for a new value.
fn menu_text(choices: &[Choice], allow_new: bool, new: bool) -> String {
    let choices = choice_values(choices);
    let listed = match (choices.is_empty(), allow_new) {
        (true, true) => "a new name".to_string(),
        (false, true) => format!("{}, or a new name", choices.join(", ")),
        _ => choices.join(", "),
    };
    if new {
        format!("new \u{b7} will be created \u{b7} {listed}")
    } else {
        listed
    }
}

/// A list's parts: `name, kind (int, ref, text), extra? (unique, accounts)`.
fn parts_text(parts: &[FormPart]) -> String {
    parts
        .iter()
        .map(|part| {
            let mark = if part.required { "" } else { "?" };
            let offered = match &part.control {
                PartControl::Menu { choices } => choice_values(choices),
                PartControl::Text { suggest } => choice_values(suggest),
            };
            if offered.is_empty() {
                format!("{}{mark}", part.name)
            } else {
                format!("{}{mark} ({})", part.name, offered.join(", "))
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn choice_values(choices: &[Choice]) -> Vec<String> {
    choices.iter().map(|choice| choice.value.clone()).collect()
}

fn header_text(generator: &Generator) -> String {
    let mut text = format!(
        "{} ({}): {}\n",
        generator.id, generator.language, generator.name
    );
    for line in [&generator.summary, &generator.description] {
        if !line.is_empty() {
            text.push_str(&format!("  {line}\n"));
        }
    }
    text
}

fn input_rows(wired: &Wired, generator: &Generator) -> Vec<Vec<String>> {
    let built_ins = Given::default().with_project_folder(&wired.project.root);
    generator
        .inputs
        .iter()
        .map(|(name, input)| {
            let now = match &input.kind {
                InputKind::Enum { .. } | InputKind::Fixed { .. } => {
                    match choices_for(&wired.input_sources(), generator, &built_ins, name) {
                        Ok(choices) => format!("choices now: {}", choices.join(", ")),
                        Err(stop) => format!("({})", input_stop_text(&stop)),
                    }
                }
                InputKind::List { pattern, .. } => format!("one item: {}", pattern.written()),
                _ => String::new(),
            };
            let kind = if input.optional {
                format!("{} (optional)", input.kind.word())
            } else {
                input.kind.word().to_string()
            };
            vec![name.clone(), kind, input.prompt.clone(), now]
        })
        .collect()
}

fn edit_rows(generator: &Generator) -> Vec<Vec<String>> {
    generator
        .edits
        .iter()
        .map(|edit| {
            let body = match edit.body() {
                EditBody::Template(name) => format!("from templates/{name}"),
                EditBody::Text(_) => "a fixed text".into(),
                EditBody::Copy(file) => format!("copied from files/{file}"),
            };
            let when = match edit {
                Edit::Create {
                    owner: FileOwner::Spellbook,
                    ..
                } => "owned: spellbook sync writes it again".to_string(),
                Edit::Create {
                    on_exists: OnExists::Error,
                    ..
                } => "stops if it exists".to_string(),
                Edit::Create {
                    on_exists: OnExists::Skip,
                    ..
                } => "skipped if it exists".to_string(),
                Edit::Insert { at, on_missing, .. } => format!(
                    "inserted at {}{}",
                    at.join(" or "),
                    match on_missing {
                        OnMissing::Error => "",
                        OnMissing::Skip => ", skipped if missing",
                    }
                ),
            };
            vec![edit.path().to_string(), body, when]
        })
        .collect()
}

/// Each hole once, in the order the templates hold them, marked when the inputs fill it.
fn hole_rows(generator: &Generator) -> Vec<Vec<String>> {
    let mut seen: Vec<String> = Vec::new();
    let mut rows = Vec::new();
    for text in generator.templates.values() {
        let stood = holes_stood_in(text).unwrap_or_default();
        let nodes = parse_body(&stood.text).unwrap_or_default();
        for hole in holes_in(&nodes) {
            if let Node::Hole {
                name,
                kind,
                instruction,
                ..
            } = *hole
                && !seen.iter().any(|known| known == stood.written_name(name))
            {
                let name = stood.written_name(name);
                seen.push(name.to_string());
                let filled = match generator.holes.get(name) {
                    Some(HoleSource::Derived { .. }) => "filled from the inputs".to_string(),
                    Some(HoleSource::Filled { guide: Some(guide) }) => {
                        format!("guide: {}", guide.path)
                    }
                    Some(HoleSource::Filled { guide: None }) | None => String::new(),
                };
                rows.push(vec![name.into(), kind.into(), instruction.into(), filled]);
            }
        }
    }
    rows
}
