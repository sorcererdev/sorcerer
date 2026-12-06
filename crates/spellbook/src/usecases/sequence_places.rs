//! Where a generator stands in the project's sequences: the one that starts a sequence, or a
//! step of one. Said in the generator list, in the plan of a start and after its apply, so a
//! generate on its own never silently starts a sequence.

use std::path::Path;

use sorcerer_core::ports::view::CodebaseView;

use crate::domain::model_conventions::ModelConventions;
use crate::domain::plan::Plan;
use crate::domain::sequence::Sequence;
use crate::ports::sequences::Sequences;
use crate::ports::shapes::Shapes;
use crate::usecases::apply_plan::AppliedGeneration;
use crate::usecases::find_aggregates::root_in_file;

/// The sequences that load, in file order; a broken one is left out.
pub fn loaded_sequences(sequences: &dyn Sequences) -> Vec<Sequence> {
    sequences.all().into_iter().filter_map(Result::ok).collect()
}

/// The sequences as the slice of references the functions here take.
pub fn as_refs(loaded: &[Sequence]) -> Vec<&Sequence> {
    loaded.iter().collect()
}

/// The plan with the note of the sequence its generator starts first among its notes; the plan
/// itself when its generator starts none, or when it is a fix.
pub fn with_start_note(plan: Plan, sequences: &[&Sequence]) -> Plan {
    let note = match plan.fix {
        None => start_note_text(sequences, &plan.generator),
        Some(_) => None,
    };
    match note {
        Some(note) => Plan {
            notes: std::iter::once(note).chain(plan.notes).collect(),
            ..plan
        },
        None => plan,
    }
}

/// What to say after an apply of a start's plan: the sentence for the first written file that
/// reads as a root. `None` when the generator starts no sequence or no written file reads as a
/// root yet (the model is not finished).
pub fn begun_after_apply(
    sequences: &[&Sequence],
    applied: &AppliedGeneration,
    view: &dyn CodebaseView,
    shapes: &dyn Shapes,
    conventions: &ModelConventions,
) -> Option<String> {
    if applied.plan.fix.is_some() {
        return None;
    }
    let root = applied
        .written
        .iter()
        .find_map(|path| root_in_file(view, shapes, conventions, Path::new(path))?.ok())?;
    begun_sentence(sequences, &applied.plan.generator, &root.name)
}

/// Where a generator stands, for the generator list. The first sequence (in file order) that
/// names it wins; `None` when none does.
///
/// Example: `starts Aggregate (3 steps)` for a start, `Aggregate step 2` for the generator of
/// the second step.
pub fn in_sequence_text(sequences: &[&Sequence], generator: &str) -> Option<String> {
    sequences.iter().find_map(|sequence| {
        if sequence.start.as_deref() == Some(generator) {
            return Some(format!(
                "starts {} ({})",
                sequence.name,
                steps_text(sequence.steps.len())
            ));
        }
        let position = sequence
            .steps
            .iter()
            .position(|step| step.generator.as_deref() == Some(generator))?;
        Some(format!("{} step {}", sequence.name, position + 1))
    })
}

/// The note a start's plan carries, naming the first two steps; `None` when the generator
/// starts no sequence.
///
/// Example: `This starts Aggregate: 3 steps. After this: Domain model, then Persistence.`
pub fn start_note_text(sequences: &[&Sequence], generator: &str) -> Option<String> {
    let sequence = sequence_started_by(sequences, generator)?;
    let names: Vec<&str> = sequence
        .steps
        .iter()
        .take(2)
        .map(|step| step.name.as_str())
        .collect();
    let after = match names.as_slice() {
        [] => String::new(),
        _ => format!(" After this: {}.", names.join(", then ")),
    };
    Some(format!(
        "This starts {}: {}.{after}",
        sequence.name,
        steps_text(sequence.steps.len())
    ))
}

/// What is said once a start's files are written and one reads as a root.
///
/// Example: `Routine starts Aggregate (3 steps). Next: Domain model.`
pub fn begun_text(flow: &str, total: usize, root: &str, first_step: &str) -> String {
    format!(
        "{root} starts {flow} ({}). Next: {first_step}.",
        steps_text(total)
    )
}

/// A count of steps, in the singular for one.
///
/// Example: `1 step`, `3 steps`.
fn steps_text(count: usize) -> String {
    match count {
        1 => "1 step".to_string(),
        n => format!("{n} steps"),
    }
}

/// The sentence for the root a start made, or `None` when the generator starts no sequence (or
/// the sequence has no step).
pub fn begun_sentence(sequences: &[&Sequence], generator: &str, root: &str) -> Option<String> {
    let sequence = sequence_started_by(sequences, generator)?;
    let first = sequence.steps.first()?;
    Some(begun_text(
        &sequence.name,
        sequence.steps.len(),
        root,
        &first.name,
    ))
}

fn sequence_started_by<'s>(sequences: &[&'s Sequence], generator: &str) -> Option<&'s Sequence> {
    sequences
        .iter()
        .copied()
        .find(|sequence| sequence.start.as_deref() == Some(generator))
}
