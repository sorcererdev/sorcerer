//! `spellbook steps [<sequence> --set root=NAME [--check] [--json]]`: the project's sequences,
//! or where a root stands in one, as the editor's checklist shows it.

use std::io::Write;

use anyhow::Result;

use super::arguments::StepsArgs;
use crate::adapters::wiring::Wired;
use crate::domain::aggregate_record::CheckResult;
use crate::domain::inputs::Given;
use crate::domain::sequence::{Sequence, no_sequence_text};
use crate::domain::step_status::{Checklist, Trusted, steps_text};
use crate::ports::sequences::Sequences;
use crate::usecases::choices_for::InputSources;
use crate::usecases::list_generators::list_sequences;
use crate::usecases::run_check::{CheckStop, check_stop_text, run_check};
use crate::usecases::sequence_status::sequence_status;

/// Lists the sequences, or prints the root's checklist (with `--check`, after running the check
/// of every step whose files are there with no hole open, and keeping the results). Exit 0 when
/// printed; 1 when a check ran and failed, or its result could not be kept; 2 for an unknown
/// sequence or root.
///
/// Example: `spellbook steps aggregate --set root=Workout` prints `✔ 1  Domain model …`.
pub(super) fn steps(
    wired: &Wired,
    asked: &StepsArgs,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32> {
    let Some(id) = &asked.sequence else {
        return list(wired, out);
    };
    let sequence = match wired.sequences.named(id) {
        Some(Ok(sequence)) => sequence,
        Some(Err(problem)) => return stop(err, &problem.to_string()),
        None => return stop(err, &no_sequence_text(id)),
    };
    let given = Given::from_pairs(&asked.set)
        .map_err(|pair| anyhow::anyhow!("--set {pair}: write INPUT=VALUE"))?;
    let Some(root) = given.get(&sequence.input).map(str::to_string) else {
        return stop(err, &no_root_text(&sequence.input));
    };
    let sources = wired.input_sources();
    let deps = wired.status_deps(&sources);
    if let Err(sentence) = sequence_status(&deps, &sequence, &root, Trusted::Yes) {
        return stop(err, &sentence);
    }
    let checked = match asked.check {
        true => run_every_check(wired, &sources, &sequence, &root, err)?,
        false => Checked::default(),
    };
    let checklist = Checklist {
        output_tail: checked.failed.last().map(|failed| failed.tail.clone()),
        ..sequence_status(&deps, &sequence, &root, Trusted::Yes).map_err(anyhow::Error::msg)?
    };
    print_checklist(&checklist, &checked, asked.json, out)?;
    Ok(match checked.failed.is_empty() && !checked.not_kept {
        true => 0,
        false => 1,
    })
}

/// The checks that ran: each failure with its last lines, and whether a result could not be
/// kept.
#[derive(Default)]
struct Checked {
    failed: Vec<FailedCheck>,
    not_kept: bool,
}

struct FailedCheck {
    number: usize,
    name: String,
    tail: Vec<String>,
}

/// Runs each step's check in order; a step that waits (files missing, holes open) is said on
/// the error stream and skipped.
fn run_every_check(
    wired: &Wired,
    sources: &InputSources,
    sequence: &Sequence,
    root: &str,
    err: &mut dyn Write,
) -> Result<Checked> {
    let deps = wired.check_deps(sources);
    let numbered = sequence
        .steps
        .iter()
        .enumerate()
        .map(|(i, step)| (i + 1, step));
    numbered.filter(|(_, step)| step.check.is_some()).try_fold(
        Checked::default(),
        |checked, (number, step)| match run_check(&deps, sequence, root, number) {
            Ok(ran) if ran.result == CheckResult::Failed => {
                let failed = FailedCheck {
                    number,
                    name: step.name.clone(),
                    tail: ran.output_tail,
                };
                Ok(Checked {
                    failed: checked.failed.into_iter().chain([failed]).collect(),
                    ..checked
                })
            }
            Ok(_) => Ok(checked),
            Err(stop @ CheckStop::Waits(_)) => {
                writeln!(err, "{}", step_said_text(number, &step.name, &stop))?;
                Ok(checked)
            }
            Err(stop) => {
                writeln!(err, "{}", step_said_text(number, &step.name, &stop))?;
                Ok(Checked {
                    not_kept: true,
                    ..checked
                })
            }
        },
    )
}

fn list(wired: &Wired, out: &mut dyn Write) -> Result<i32> {
    let listed = list_sequences(&wired.sequences);
    let width = wired
        .sequences
        .all()
        .iter()
        .map(|loaded| match loaded {
            Ok(sequence) => sequence.id.chars().count(),
            Err(problem) => problem.sequence.chars().count(),
        })
        .max()
        .unwrap_or(0);
    for loaded in listed {
        let line = match loaded {
            Ok(sequence) => format!(
                "{:width$}   {}   {}",
                sequence.id, sequence.name, sequence.summary
            ),
            Err(problem) => format!("{:width$}   (does not load: {problem})", problem.sequence),
        };
        writeln!(out, "{}", line.trim_end())?;
    }
    Ok(0)
}

fn print_checklist(
    checklist: &Checklist,
    checked: &Checked,
    json: bool,
    out: &mut dyn Write,
) -> Result<()> {
    if json {
        writeln!(out, "{:#}", serde_json::to_value(checklist)?)?;
        return Ok(());
    }
    for line in steps_text(checklist) {
        writeln!(out, "{line}")?;
    }
    for failed in &checked.failed {
        writeln!(out, "\n{}", failed_head_text(failed))?;
        for line in &failed.tail {
            writeln!(out, "  {line}")?;
        }
    }
    Ok(())
}

fn stop(err: &mut dyn Write, sentence: &str) -> Result<i32> {
    writeln!(err, "{sentence}")?;
    Ok(2)
}

// The command's text.

fn no_root_text(input: &str) -> String {
    format!("give the root: --set {input}=NAME (spellbook model lists them)")
}

/// `step 2 (Persistence): check waits: 1 hole open in …`.
fn step_said_text(number: usize, name: &str, stop: &CheckStop) -> String {
    format!("step {number} ({name}): {}", check_stop_text(stop))
}

/// `step 2 (Persistence) failed; its last lines:`.
fn failed_head_text(failed: &FailedCheck) -> String {
    format!(
        "step {} ({}) failed; its last lines:",
        failed.number, failed.name
    )
}
