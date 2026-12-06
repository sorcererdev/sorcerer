//! The generators of a project, as `spellbook list` and the editor's picker show them, and its
//! sequences, as `spellbook steps` lists them.

use std::path::Path;

use serde::Serialize;

use crate::domain::generator::{Generator, Input, InputKind, NewValues};
use crate::domain::generator_problems::GeneratorProblem;
use crate::domain::inputs::{Given, Values};
use crate::domain::sequence::{Sequence, SequenceProblem};
use crate::ports::generators::Generators;
use crate::ports::sequences::Sequences;
use crate::usecases::sequence_places::in_sequence_text;

/// A generator in a line: its name, what it makes, and the inputs it asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GeneratorSummary {
    pub id: String,
    pub name: String,
    pub summary: String,
    /// Where the generator stands in a sequence (`starts Aggregate (3 steps)`, `Aggregate step
    /// 2`); `null` in the JSON when it is in none.
    pub in_sequence: Option<String>,
    pub inputs: Vec<InputSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InputSummary {
    pub name: String,
    /// `ident`, `enum` or `text`.
    #[serde(rename = "type")]
    pub kind: String,
    /// The question an editor's box asks: the input's `help`, else its `prompt`.
    pub prompt: String,
    /// The short name to show beside the input: its `label`, else its `prompt`.
    pub label: String,
    pub optional: bool,
    /// What an empty answer gives, when the generator says (`default = "50"`); the editors
    /// offer it in the box they ask in. A default that reads only the built-ins comes filled
    /// (`"{= project =}"` is `sisyphus`); one that reads another input is left out, since only
    /// the plan knows that input (an input left empty gets it there). Left out of the JSON when
    /// there is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    /// Whether an enum takes a name none of its choices is (`allow_new = true`), so an editor
    /// offers to type a new one. Left out of the JSON when it does not.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub allow_new: bool,
}

/// Every generator of the project, by name, each summarised or the problem that stopped it. The
/// project's root folder gives the built-in `project` a default may read; the sequences say where
/// each generator stands in one.
pub fn list_generators(
    generators: &dyn Generators,
    sequences: &[&Sequence],
    project_root: &Path,
) -> Vec<Result<GeneratorSummary, GeneratorProblem>> {
    let built_ins = Given::default().with_project_folder(project_root);
    generators
        .all()
        .into_iter()
        .map(|loaded| loaded.map(|generator| summary_of(&generator, sequences, &built_ins)))
        .collect()
}

fn summary_of(
    generator: &Generator,
    sequences: &[&Sequence],
    built_ins: &Given,
) -> GeneratorSummary {
    GeneratorSummary {
        id: generator.id.clone(),
        name: generator.name.clone(),
        summary: generator.summary.clone(),
        in_sequence: in_sequence_text(sequences, &generator.id),
        inputs: generator
            .inputs
            .iter()
            .map(|(name, input)| InputSummary {
                name: name.clone(),
                kind: input.kind.word().into(),
                prompt: input.help_text().to_string(),
                label: input.label_text().to_string(),
                optional: input.optional,
                default: default_from_built_ins(generator, built_ins, name, input),
                allow_new: matches!(
                    input.kind,
                    InputKind::Enum {
                        allow_new: NewValues::Allowed,
                        ..
                    }
                ),
            })
            .collect(),
    }
}

/// The input's default filled over the built-ins, when it reads no other input.
fn default_from_built_ins(
    generator: &Generator,
    built_ins: &Given,
    name: &str,
    input: &Input,
) -> Option<String> {
    if !input.default_uses().is_empty() {
        return None;
    }
    Values::default()
        .default_of(generator, built_ins, name, input)
        .ok()
        .flatten()
}

/// A sequence as `spellbook steps` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SequenceSummary {
    pub id: String,
    pub name: String,
    pub summary: String,
}

/// Every sequence of the project, by id, each summarised or the problem that stopped it.
pub fn list_sequences(sequences: &dyn Sequences) -> Vec<Result<SequenceSummary, SequenceProblem>> {
    sequences
        .all()
        .into_iter()
        .map(|loaded| {
            loaded.map(|sequence| SequenceSummary {
                id: sequence.id,
                name: sequence.name,
                summary: sequence.summary,
            })
        })
        .collect()
}
