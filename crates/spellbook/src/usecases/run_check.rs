//! A step's check, run for one root: the project's own command over the step's files, its result
//! kept in the root's record against the fingerprint of the files it covered.

use std::path::Path;
use std::time::Duration;

use crate::domain::aggregate::Aggregate;
use crate::domain::aggregate_record::{
    AggregateRecord, CheckRun, Choices, ShapeLines, record_path, record_problem_text,
};
use crate::domain::sequence::{Sequence, Step};
use crate::ports::check_runner::CheckRunner;
use crate::ports::clock::Clock;
use crate::ports::workspace::{Workspace, write_refused_text};
use crate::usecases::open_holes::open_holes;
use crate::usecases::sequence_status::{
    RootInSequence, StatusDeps, aggregates_of, covered_files, covered_fingerprint, root_in_sequence,
};

pub use crate::ports::check_runner::CheckRan;

/// What running a check reads and writes.
pub struct CheckDeps<'a> {
    pub status: StatusDeps<'a>,
    pub runner: &'a dyn CheckRunner,
    /// Where the record is written.
    pub workspace: &'a dyn Workspace,
    pub clock: &'a dyn Clock,
    /// Where the check runs.
    pub project_root: &'a Path,
}

/// Why a check did not run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckStop {
    /// No aggregates, or no root by that name: the sentence.
    Root(String),
    /// No step has this number (from 1).
    NoSuchStep { number: usize, steps: usize },
    /// The step names no check.
    NoCheck { step: String },
    /// The step's files are not all there, or holes are open in them: the sentence.
    Waits(String),
    /// The root's record does not read: the record's sentence.
    Record(String),
    /// The record could not be written.
    Write(String),
}

/// Runs the check of step `number` (from 1) of the sequence for the root, and keeps its result
/// in the root's record.
///
/// Story: (1) the root, its record read strictly (a broken record stops the check: rewriting it
/// would lose what it says) and the step; (2) the step's files all there and no hole open in
/// what it covers, or the check waits (it would only fail on the placeholders); (3) the
/// fingerprint of the covered files; (4) the command, run in the project's root until its
/// timeout; (5) `[checks.<generator>]` put in the record, which is made when there is none.
///
/// Example: step 2 of `aggregate` for Workout with `workout_repo.rs` written runs its `check`
/// and writes `[checks.persistence] result = "passed"`.
pub fn run_check(
    deps: &CheckDeps,
    sequence: &Sequence,
    root: &str,
    number: usize,
) -> Result<CheckRan, CheckStop> {
    let found = aggregates_of(&deps.status, sequence).map_err(CheckStop::Root)?;
    let here = root_in_sequence(&deps.status, found, root).map_err(CheckStop::Root)?;
    let earlier = record_as_it_reads(&deps.status, here.aggregate)?;
    let step = step_numbered(sequence, number)?;
    let Some((args, timeout_secs)) = step
        .check_args(&here.pairs)
        .zip(step.check.as_ref().map(|check| check.timeout_secs))
    else {
        return Err(CheckStop::NoCheck {
            step: step.name.clone(),
        });
    };
    ready_to_check(&deps.status, step, &here)?;
    let covered = covered_files(step, &here);
    let covers = covered_fingerprint(deps.status.sources.view, &covered);
    let ran = deps
        .runner
        .run(&args, deps.project_root, Duration::from_secs(timeout_secs));
    let run = CheckRun {
        result: ran.result,
        at: deps.clock.now().to_rfc3339(),
        covers: covers.text().to_string(),
        files: covered,
    };
    keep_in_record(deps, here.aggregate, earlier, &step.generator, run)?;
    Ok(ran)
}

/// The root's record as it reads; `None` when it has none.
fn record_as_it_reads(
    deps: &StatusDeps,
    aggregate: &Aggregate,
) -> Result<Option<AggregateRecord>, CheckStop> {
    deps.sources
        .records
        .read(&aggregate.feature, &aggregate.name)
        .map_err(|problem| CheckStop::Record(record_problem_text(&problem)))
}

fn step_numbered(sequence: &Sequence, number: usize) -> Result<&Step, CheckStop> {
    number
        .checked_sub(1)
        .and_then(|index| sequence.steps.get(index))
        .ok_or(CheckStop::NoSuchStep {
            number,
            steps: sequence.steps.len(),
        })
}

/// Every file `exists` names is there, and no hole is open in the files the step covers.
fn ready_to_check(deps: &StatusDeps, step: &Step, here: &RootInSequence) -> Result<(), CheckStop> {
    if let Some(missing) = step
        .exists_paths(&here.pairs)
        .into_iter()
        .find(|path| !deps.sources.view.exists(Path::new(path)))
    {
        return Err(CheckStop::Waits(waits_missing_text(&missing)));
    }
    let holes = open_holes(&deps.holes, None)
        .map_err(|e| CheckStop::Waits(format!("check waits: the open holes: {e:#}")))?;
    let first_with_holes = covered_files(step, here).into_iter().find_map(|file| {
        let count = holes.iter().filter(|hole| hole.file == file).count();
        (count > 0).then_some((file, count))
    });
    match first_with_holes {
        Some((file, count)) => Err(CheckStop::Waits(waits_holes_text(&file, count))),
        None => Ok(()),
    }
}

/// The record with this check put in (a new record when there was none: the root, its feature,
/// the model's shape), written whole.
fn keep_in_record(
    deps: &CheckDeps,
    aggregate: &Aggregate,
    earlier: Option<AggregateRecord>,
    generator: &str,
    run: CheckRun,
) -> Result<(), CheckStop> {
    let record = earlier.unwrap_or_else(|| AggregateRecord {
        root: aggregate.name.clone(),
        feature: aggregate.feature.clone(),
        shape: ShapeLines::of(aggregate),
        tables: None,
        steps: Default::default(),
        shared: None,
        checks: Default::default(),
        choices: Choices::default(),
    });
    let checks = record
        .checks
        .clone()
        .into_iter()
        .chain([(generator.to_string(), run)])
        .collect();
    let after = AggregateRecord {
        shared: Some(aggregate.owner.is_none()),
        checks,
        ..record
    }
    .written();
    let path = record_path(&aggregate.feature, &aggregate.name);
    let written = match deps.status.sources.view.text(Path::new(&path)) {
        Ok(before) => deps
            .workspace
            .write_changed(Path::new(&path), &before, &after),
        Err(_) => deps.workspace.write_new(Path::new(&path), after.as_bytes()),
    };
    written.map_err(|refused| CheckStop::Write(format!("{path}: {}", write_refused_text(&refused))))
}

// The check's sentences.

/// The sentence a stop is shown as.
///
/// Example: `check waits: 2 holes open in src/features/workouts/adapters/sqlite_workout_repo.rs`.
pub fn check_stop_text(stop: &CheckStop) -> String {
    match stop {
        CheckStop::Root(why)
        | CheckStop::Waits(why)
        | CheckStop::Record(why)
        | CheckStop::Write(why) => why.clone(),
        CheckStop::NoSuchStep { number, steps } => {
            format!("there is no step {number}: the sequence has {steps}")
        }
        CheckStop::NoCheck { step } => format!("the step {step} names no check"),
    }
}

fn waits_missing_text(path: &str) -> String {
    format!("check waits: missing {path}")
}

fn waits_holes_text(file: &str, count: usize) -> String {
    match count {
        1 => format!("check waits: 1 hole open in {file}"),
        _ => format!("check waits: {count} holes open in {file}"),
    }
}
