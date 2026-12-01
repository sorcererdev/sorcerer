//! Where a root stands in a sequence, worked out from the project on every request: the files
//! each step names, the holes open in the files it covers, and its check.

use std::path::Path;

use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::ports::view::CodebaseView;

use crate::domain::aggregate::Aggregate;
use crate::domain::aggregate_record::{AggregateRecord, CheckResult};
use crate::domain::fingerprint_files::Fingerprint;
use crate::domain::record::OpenHole;
use crate::domain::sequence::{RootPairs, Sequence, Step};
use crate::domain::step_status::{
    CheckState, Checklist, RootOffered, StepFound, StepLine, StepStatus, Trusted,
};
use crate::ports::generators::Generators;
use crate::usecases::choices_for::{InputSources, aggregates_for};
use crate::usecases::find_aggregates::FoundAggregates;
use crate::usecases::open_holes::{HolesDeps, open_holes};

/// What working out a checklist reads.
pub struct StatusDeps<'a> {
    /// The files, their shapes and the records, with the aggregates read once.
    pub sources: &'a InputSources<'a>,
    pub generators: &'a dyn Generators,
    pub holes: HolesDeps<'a>,
}

/// One root in one sequence: the aggregate, its pairs, and its record when it has one that
/// reads.
pub struct RootInSequence<'s> {
    pub aggregate: &'s Aggregate,
    pub pairs: RootPairs,
    pub record: Option<AggregateRecord>,
}

/// The checklist of the root named `root` in the sequence: each step's status, in order.
/// `trusted` says whether the editor may run the checks (the command line passes
/// [`Trusted::Yes`]). An error is the sentence to stop with: no aggregates, or no root by that
/// name.
///
/// Story: (1) find the root among the project's aggregates; (2) fill the root's pairs into each
/// step; (3) for each step in order: which of its files exist, the holes open in the files it
/// covers, its check's state (the record's last result, kept only while the covered files'
/// fingerprint is the same), and whether it waits on the step before.
///
/// Example: for Workout with only `workout.rs` written, step 1 is done and step 2 not started.
pub fn sequence_status(
    deps: &StatusDeps,
    sequence: &Sequence,
    root: &str,
    trusted: Trusted,
) -> Result<Checklist, String> {
    let found = aggregates_of(deps, sequence)?;
    let here = root_in_sequence(deps, found, root)?;
    let holes = open_holes(&deps.holes, None).map_err(|e| format!("the open holes: {e:#}"))?;
    let lines = step_lines(deps, sequence, &here, &holes);
    Ok(Checklist {
        sequence: sequence.id.clone(),
        name: sequence.name.clone(),
        input: sequence.input.clone(),
        roots: roots_offered(found),
        root: root.to_string(),
        trusted,
        steps: lines.iter().map(|line| line.shown(trusted)).collect(),
        output_tail: None,
        problem: None,
    })
}

/// The project's aggregates, read with the `model.toml` the sequence's first generator loaded
/// with (every generator of a project loads with the same one).
pub fn aggregates_of<'s>(
    deps: &'s StatusDeps,
    sequence: &Sequence,
) -> Result<&'s FoundAggregates, String> {
    let first = &sequence.steps[0].generator;
    let generator = deps
        .generators
        .named(first)
        .ok_or_else(|| format!("the project has no generator `{first}`"))?
        .map_err(|problem| problem.to_string())?;
    aggregates_for(deps.sources, &generator)
        .map_err(|stop| crate::domain::inputs::input_stop_text(&stop))
}

/// The root named so, with its pairs and its record (a record that does not read counts as
/// none: the status never rests on it).
pub fn root_in_sequence<'s>(
    deps: &StatusDeps,
    found: &'s FoundAggregates,
    root: &str,
) -> Result<RootInSequence<'s>, String> {
    let aggregate = found
        .named(root)
        .map_err(|stop| found.name_stop_sentence(root, &stop))?;
    let record = deps
        .sources
        .records
        .read(&aggregate.feature, &aggregate.name)
        .ok()
        .flatten();
    Ok(RootInSequence {
        aggregate,
        pairs: RootPairs::of(&aggregate.datum()),
        record,
    })
}

/// Each step's line, in order, each after the status of the one before.
fn step_lines(
    deps: &StatusDeps,
    sequence: &Sequence,
    here: &RootInSequence,
    holes: &[OpenHole],
) -> Vec<StepLine> {
    sequence
        .steps
        .iter()
        .enumerate()
        .fold(Vec::new(), |lines: Vec<StepLine>, (index, step)| {
            let before = lines.last().map(|line| (line.number, &line.status));
            let found = step_found(deps, step, here, holes);
            let line = StepLine {
                number: index + 1,
                name: step.name.clone(),
                generator: step.generator.clone(),
                status: StepStatus::of(before, &found),
                files_there: found
                    .exists
                    .iter()
                    .filter(|(_, there)| *there)
                    .map(|(path, _)| path.clone())
                    .collect(),
                check: found.check,
                command: step.check_args(&here.pairs),
            };
            lines.into_iter().chain([line]).collect()
        })
}

/// What the project says of one step: its files, the holes open in what it covers, its check.
fn step_found(
    deps: &StatusDeps,
    step: &Step,
    here: &RootInSequence,
    holes: &[OpenHole],
) -> StepFound {
    let view = deps.sources.view;
    let exists = step
        .exists_paths(&here.pairs)
        .into_iter()
        .map(|path| {
            let there = view.exists(Path::new(&path));
            (path, there)
        })
        .collect();
    let covered = covered_files(step, here);
    StepFound {
        exists,
        holes_open: holes_open_in(&covered, holes),
        holes: step.done.holes,
        check: check_state(view, step, here),
    }
}

/// The files a step covers, sorted and each once: the paths its `exists` names, the files the
/// record says its generator wrote, and the aggregate's own file.
pub fn covered_files(step: &Step, here: &RootInSequence) -> Vec<String> {
    let written = here
        .record
        .iter()
        .flat_map(|record| record.steps.get(&step.generator))
        .flat_map(|run| run.files.iter().cloned());
    let mut files: Vec<String> = step
        .exists_paths(&here.pairs)
        .into_iter()
        .chain(written)
        .chain([forward_slashes(&here.aggregate.file)])
        .collect();
    files.sort();
    files.dedup();
    files
}

/// Each covered file with holes open, and how many, in the files' order.
fn holes_open_in(covered: &[String], holes: &[OpenHole]) -> Vec<(String, usize)> {
    covered
        .iter()
        .map(|file| {
            let count = holes.iter().filter(|hole| &hole.file == file).count();
            (file.clone(), count)
        })
        .filter(|(_, count)| *count > 0)
        .collect()
}

/// The step's check for the files as they are now: the record's last result when the covered
/// files' fingerprint is still the one it was taken against, `FilesChanged` when not, `NotRun`
/// when the record has none.
fn check_state(view: &dyn CodebaseView, step: &Step, here: &RootInSequence) -> CheckState {
    if step.check.is_none() {
        return CheckState::NotDeclared;
    }
    let kept = here
        .record
        .as_ref()
        .and_then(|record| record.checks.get(&step.generator));
    let Some(kept) = kept else {
        return CheckState::NotRun;
    };
    let now = covered_fingerprint(view, &covered_files(step, here));
    match (now.text() == kept.covers, kept.result) {
        (false, _) => CheckState::FilesChanged,
        (true, CheckResult::Passed) => CheckState::Passed {
            at: kept.at.clone(),
        },
        (true, CheckResult::Failed) => CheckState::Failed {
            at: kept.at.clone(),
        },
    }
}

/// The fingerprint of these files as the view has them now (a missing file counts as empty).
pub fn covered_fingerprint(view: &dyn CodebaseView, files: &[String]) -> Fingerprint {
    let texts: Vec<(String, String)> = files
        .iter()
        .map(|file| {
            let text = view.text(Path::new(file)).unwrap_or_default();
            (file.clone(), text)
        })
        .collect();
    Fingerprint::of(&texts)
}

/// Every aggregate as the menu at the top offers it.
fn roots_offered(found: &FoundAggregates) -> Vec<RootOffered> {
    found
        .choices()
        .into_iter()
        .map(|choice| RootOffered {
            value: choice.value,
            label: choice.label,
        })
        .collect()
}
