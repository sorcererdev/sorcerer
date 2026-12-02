//! A step's check, run for one root: the project's own command over the step's files, its result
//! kept in the root's record with the command and the fingerprint of the files it covered.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use crate::domain::aggregate::Aggregate;
use crate::domain::aggregate_record::{
    AggregateRecord, CheckRun, record_path, record_problem_text,
};
use crate::domain::fingerprint_files::{FileRead, Fingerprint};
use crate::domain::sequence::{Sequence, Step};
use crate::ports::check_runner::CheckRunner;
use crate::ports::clock::Clock;
use crate::ports::workspace::{Workspace, WriteRefused, write_refused_text};
use crate::usecases::open_holes::holes_still_open;
use crate::usecases::sequence_status::{
    RootInSequence, StatusDeps, aggregates_of, covered_files, covered_reads, holes_holding_back,
    root_in_sequence,
};

pub use crate::ports::check_runner::CheckRan;

/// How many times the record is read again and written when another writer changed it in
/// between (an apply in the editor, a check from the command line).
const RECORD_TRIES: usize = 3;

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

/// Why a check did not run, or why its result was not kept.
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
    /// A covered file changed while the check ran, so its result is not kept: the sentence.
    FilesChanged(String),
}

/// The step's check for this root: its command, filled, and how long it may run.
struct StepCheck {
    args: Vec<String>,
    timeout: Duration,
}

/// Runs the check of step `number` (from 1) of the sequence for the root, and keeps its result
/// in the root's record.
///
/// Story: (1) the root, its record read strictly (a broken record stops the check: rewriting it
/// would lose what it says), the step and its command; (2) the step's files all there and no
/// hole holding it back, or the check waits (it would only fail on the placeholders); (3) the
/// covered files read before and after the command runs in the project's root until its
/// timeout, and nothing kept when they changed meanwhile (the result would be for neither
/// text); (4) `[checks.<sequence>.<generator>]` put into the record as it is when the check
/// ends, so whatever was written to it meanwhile stays.
///
/// Example: step 2 of `aggregate` for Workout with `workout_repo.rs` written runs its `check`
/// and writes `[checks.aggregate.persistence] result = "passed"`.
pub fn run_check(
    deps: &CheckDeps,
    sequence: &Sequence,
    root: &str,
    number: usize,
) -> Result<CheckRan, CheckStop> {
    let found = aggregates_of(&deps.status, sequence).map_err(CheckStop::Root)?;
    let here =
        root_in_sequence(&deps.status, found, sequence, Some(root)).map_err(CheckStop::Root)?;
    record_reads(&deps.status, here.aggregate)?;
    let step = step_numbered(sequence, number)?;
    let check = check_of(step, &here)?;
    ready_to_check(&deps.status, step, &here)?;
    let covered = covered_files(step, &here);
    let before = covered_reads(deps.status.sources.view, &covered);
    let ran = deps
        .runner
        .run(&check.args, deps.project_root, check.timeout);
    let after = covered_reads(deps.status.sources.view, &covered);
    files_unchanged(&before, &after)?;
    let run = CheckRun {
        result: ran.result,
        at: deps.clock.now().to_rfc3339(),
        command: check.args,
        covers: Fingerprint::of(&after).text().to_string(),
        files: covered,
        each: each_fingerprint(&after),
    };
    keep_in_record(deps, here.aggregate, &sequence.id, &step.generator, &run)?;
    Ok(ran)
}

/// The root's record reads, or there is none.
fn record_reads(deps: &StatusDeps, aggregate: &Aggregate) -> Result<(), CheckStop> {
    deps.sources
        .records
        .read(&aggregate.feature, &aggregate.name)
        .map(|_| ())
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

fn check_of(step: &Step, here: &RootInSequence) -> Result<StepCheck, CheckStop> {
    match (step.check_args(&here.pairs), &step.check) {
        (Some(args), Some(check)) => Ok(StepCheck {
            args,
            timeout: Duration::from_secs(check.timeout_secs),
        }),
        _ => Err(CheckStop::NoCheck {
            step: step.name.clone(),
        }),
    }
}

/// Every file `exists` names is there, and no hole holds the step back.
fn ready_to_check(deps: &StatusDeps, step: &Step, here: &RootInSequence) -> Result<(), CheckStop> {
    if let Some(missing) = step
        .exists_paths(&here.pairs)
        .into_iter()
        .find(|path| !deps.sources.view.exists(Path::new(path)))
    {
        return Err(CheckStop::Waits(waits_missing_text(&missing)));
    }
    let holes = holes_still_open(&deps.holes, None)
        .map_err(|e| CheckStop::Waits(format!("check waits: the open holes: {e:#}")))?;
    match holes_holding_back(step, here, &holes).first() {
        Some((file, count)) => Err(CheckStop::Waits(waits_holes_text(file, *count))),
        None => Ok(()),
    }
}

/// The covered files read the same after the check as before it.
fn files_unchanged<T: PartialEq>(
    before: &[(String, T)],
    after: &[(String, T)],
) -> Result<(), CheckStop> {
    let changed: Vec<&str> = before
        .iter()
        .zip(after)
        .filter(|((_, was), (_, is))| was != is)
        .map(|((file, _), _)| file.as_str())
        .collect();
    match changed.is_empty() {
        true => Ok(()),
        false => Err(CheckStop::FilesChanged(changed_while_running_text(
            &changed,
        ))),
    }
}

/// Each file's own fingerprint, by its path, as the record keeps it in `each`.
fn each_fingerprint(reads: &[(String, FileRead)]) -> BTreeMap<String, String> {
    reads
        .iter()
        .map(|(path, read)| {
            let fingerprint = Fingerprint::of_one(path, read);
            (path.clone(), fingerprint.text().to_string())
        })
        .collect()
}

/// The record as it is now with this check put in (a new record when there is none: the root,
/// its feature, the model's shape), written over the very text it was read from. When another
/// writer changed it in between, it is read and written again, at most [`RECORD_TRIES`] times.
fn keep_in_record(
    deps: &CheckDeps,
    aggregate: &Aggregate,
    sequence: &str,
    generator: &str,
    run: &CheckRun,
) -> Result<(), CheckStop> {
    let path = record_path(&aggregate.feature, &aggregate.name);
    let written = (0..RECORD_TRIES)
        .map(|_| write_record_once(deps, aggregate, &path, sequence, generator, run))
        .find(|written| !matches!(written, Err(KeepStop::Changed)))
        .unwrap_or(Err(KeepStop::Changed));
    written.map_err(|stop| match stop {
        KeepStop::Record(why) => CheckStop::Record(why),
        KeepStop::Changed => CheckStop::Write(write_failed_text(&path, &WriteRefused::Changed)),
        KeepStop::Refused(refused) => CheckStop::Write(write_failed_text(&path, &refused)),
    })
}

/// Why one write of the record did not happen.
enum KeepStop {
    /// The record no longer reads: its sentence.
    Record(String),
    /// Another writer changed it between the read and the write.
    Changed,
    Refused(WriteRefused),
}

fn write_record_once(
    deps: &CheckDeps,
    aggregate: &Aggregate,
    path: &str,
    sequence: &str,
    generator: &str,
    run: &CheckRun,
) -> Result<(), KeepStop> {
    let before = deps.status.sources.view.text(Path::new(path)).ok();
    let record = match &before {
        Some(text) => AggregateRecord::read_file(path, text)
            .map_err(|problem| KeepStop::Record(record_problem_text(&problem)))?,
        None => AggregateRecord::new_for(aggregate),
    };
    let after = AggregateRecord {
        shared: Some(aggregate.owner.is_none()),
        ..record.with_check(sequence, generator, run.clone())
    }
    .written();
    let written = match &before {
        Some(before) => deps
            .workspace
            .write_changed(Path::new(path), before, &after),
        None => deps.workspace.write_new(Path::new(path), after.as_bytes()),
    };
    written.map_err(|refused| match refused {
        WriteRefused::Changed | WriteRefused::Exists => KeepStop::Changed,
        other => KeepStop::Refused(other),
    })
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
        | CheckStop::Write(why)
        | CheckStop::FilesChanged(why) => why.clone(),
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

/// `files changed while the check ran (stow/workouts/workout.txt): run it again`.
fn changed_while_running_text(files: &[&str]) -> String {
    format!(
        "files changed while the check ran ({}): run it again",
        files.join(", ")
    )
}

fn write_failed_text(path: &str, refused: &WriteRefused) -> String {
    format!("{path}: {}", write_refused_text(refused))
}
