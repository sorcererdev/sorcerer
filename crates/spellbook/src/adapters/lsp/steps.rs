//! A sequence in the editor: `spellbook.steps` answers a root's checklist, and `spellbook.check`
//! runs one step's check on a thread of its own (only in a project on the user's trust list,
//! trusted with its check commands as they are now, and one check per root at a time), then
//! answers the checklist again.

use std::sync::Arc;

use lsp_server::ResponseError;
use serde_json::{Value, json};
use sorcerer_lsp::Reply;

use super::commands::{invalid, stop, text_argument};
use super::{NOT_TRUSTED, Server, lock};
use crate::adapters::process_check_runner::ProcessCheckRunner;
use crate::adapters::sequence_dir::checks_trusted;
use crate::adapters::wiring::Wired;
use crate::domain::aggregate_record::CheckResult;
use crate::domain::sequence::{Sequence, no_sequence_text};
use crate::domain::step_status::{Checklist, Trusted};
use crate::ports::sequences::Sequences;
use crate::usecases::choices_for::InputSources;
use crate::usecases::run_check::{CheckDeps, CheckRan, CheckStop, check_stop_text, run_check};
use crate::usecases::sequence_status::sequence_status;

impl Server {
    /// `[sequence, root]` or `[sequence]`: the root's checklist (the first root's when none is
    /// given, so the window can open before the person picks one), from the files as the editor
    /// has them. Every reply lists the roots, for the window's root picker.
    pub(super) fn steps(&self, wired: &Wired, arguments: &[Value]) -> Result<Value, ResponseError> {
        let id = text_argument(arguments, 0)?;
        let root = match arguments.get(1) {
            None | Some(Value::Null) => None,
            Some(_) => Some(text_argument(arguments, 1)?),
        };
        Ok(match sequence_named(wired, &id) {
            Ok(sequence) => match self.checklist(wired, &sequence, root.as_deref()) {
                Ok(checklist) => json!(checklist),
                Err(sentence) => stop(&sentence),
            },
            Err(sentence) => stop(&sentence),
        })
    }

    /// `[sequence, root, step]`: runs the step's check (its number from 1) on a thread, then
    /// answers the checklist with the check's last lines when it failed (`output_tail`), or the
    /// reason it did not run (`problem`). A project not on the trust list gets the trust
    /// sentence as a stop, and nothing runs.
    pub(super) fn check(self: &Arc<Self>, wired: &Wired, arguments: &[Value], reply: Reply) {
        let asked = match check_asked(arguments) {
            Ok(asked) => asked,
            Err(e) => return reply.send(Err(e)),
        };
        if self.checks_trusted(wired) == Trusted::No {
            return reply.send(Ok(stop(NOT_TRUSTED)));
        }
        if !lock(&self.checking).insert(asked.root.clone()) {
            return reply.send(Ok(stop(&already_checking_text(&asked.root))));
        }
        let server = Arc::clone(self);
        std::thread::spawn(move || {
            let answer = server.checked(&asked);
            lock(&server.checking).remove(&asked.root);
            reply.send(Ok(answer));
        });
    }

    /// The check run and the checklist after it, as the reply.
    fn checked(&self, asked: &CheckAsked) -> Value {
        let wired = match self.wired_for_commands() {
            Ok(wired) => wired,
            Err(sentence) => return stop(&sentence),
        };
        let sequence = match sequence_named(&wired, &asked.sequence) {
            Ok(sequence) => sequence,
            Err(sentence) => return stop(&sentence),
        };
        let sources = wired.input_sources();
        let runner = ProcessCheckRunner {
            running: self.checks.clone(),
        };
        let deps = CheckDeps {
            runner: &runner,
            ..wired.check_deps(&sources)
        };
        let ran = run_check(&deps, &sequence, &asked.root, asked.step);
        if let Err(CheckStop::Root(sentence)) = &ran {
            return stop(sentence);
        }
        match self.checklist(&wired, &sequence, Some(&asked.root)) {
            Ok(checklist) => json!(with_check(checklist, ran)),
            Err(sentence) => stop(&sentence),
        }
    }

    /// The root's checklist over the files and records as the editor has them.
    fn checklist(
        &self,
        wired: &Wired,
        sequence: &Sequence,
        root: Option<&str>,
    ) -> Result<Checklist, String> {
        let view = self.view_as_edited(wired);
        let records = self.records_as_edited(wired);
        let sources = InputSources::new(&view, &wired.shapes, &records);
        let deps = wired.status_deps(&sources);
        sequence_status(&deps, sequence, root, self.checks_trusted(wired))
    }

    /// Whether the editor may run checks here: the project is on the user's trust list, with
    /// the check commands it holds now.
    fn checks_trusted(&self, wired: &Wired) -> Trusted {
        checks_trusted(self.cfg.trust.as_ref(), &wired.project.root)
    }
}

/// What `spellbook.check` was asked: the sequence, the root and the step's number (from 1).
struct CheckAsked {
    sequence: String,
    root: String,
    step: usize,
}

fn check_asked(arguments: &[Value]) -> Result<CheckAsked, ResponseError> {
    let step = arguments
        .get(2)
        .and_then(Value::as_u64)
        .and_then(|step| usize::try_from(step).ok())
        .ok_or_else(|| invalid("argument 2 must be the step's number, from 1"))?;
    Ok(CheckAsked {
        sequence: text_argument(arguments, 0)?,
        root: text_argument(arguments, 1)?,
        step,
    })
}

fn sequence_named(wired: &Wired, id: &str) -> Result<Sequence, String> {
    match wired.sequences.named(id) {
        Some(Ok(sequence)) => Ok(sequence),
        Some(Err(problem)) => Err(problem.to_string()),
        None => Err(no_sequence_text(id)),
    }
}

/// The checklist with what the check said: its last lines when it failed, or why it did not
/// run.
fn with_check(checklist: Checklist, ran: Result<CheckRan, CheckStop>) -> Checklist {
    match ran {
        Ok(ran) if ran.result == CheckResult::Failed => Checklist {
            output_tail: Some(ran.output_tail),
            ..checklist
        },
        Ok(_) => checklist,
        Err(stop) => Checklist {
            problem: Some(check_stop_text(&stop)),
            ..checklist
        },
    }
}

// The commands' text.

/// `a check for Workout is running already: wait for it to end`.
fn already_checking_text(root: &str) -> String {
    format!("a check for {root} is running already: wait for it to end")
}
