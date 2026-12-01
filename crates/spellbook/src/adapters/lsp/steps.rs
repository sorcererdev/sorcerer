//! A sequence in the editor: `spellbook.steps` answers a root's checklist, and `spellbook.check`
//! runs one step's check on a thread of its own (only in a project on the user's trust list),
//! then answers the checklist again.

use std::sync::Arc;

use lsp_server::ResponseError;
use serde_json::{Value, json};
use sorcerer_lsp::Reply;

use super::commands::{invalid, stop, text_argument};
use super::{NOT_TRUSTED, Server};
use crate::adapters::wiring::Wired;
use crate::domain::aggregate_record::CheckResult;
use crate::domain::sequence::{Sequence, no_sequence_text};
use crate::domain::step_status::{Checklist, Trusted};
use crate::ports::sequences::Sequences;
use crate::usecases::choices_for::InputSources;
use crate::usecases::run_check::{CheckRan, CheckStop, check_stop_text, run_check};
use crate::usecases::sequence_status::sequence_status;

impl Server {
    /// `[sequence, root]`: the root's checklist, from the files as the editor has them.
    pub(super) fn steps(&self, wired: &Wired, arguments: &[Value]) -> Result<Value, ResponseError> {
        let id = text_argument(arguments, 0)?;
        let root = text_argument(arguments, 1)?;
        Ok(match sequence_named(wired, &id) {
            Ok(sequence) => match self.checklist(wired, &sequence, &root) {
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
        let server = Arc::clone(self);
        std::thread::spawn(move || reply.send(Ok(server.checked(&asked))));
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
        let ran = run_check(
            &wired.check_deps(&sources),
            &sequence,
            &asked.root,
            asked.step,
        );
        if let Err(CheckStop::Root(sentence)) = &ran {
            return stop(sentence);
        }
        match self.checklist(&wired, &sequence, &asked.root) {
            Ok(checklist) => json!(with_check(checklist, ran)),
            Err(sentence) => stop(&sentence),
        }
    }

    /// The root's checklist over the files and records as the editor has them.
    fn checklist(
        &self,
        wired: &Wired,
        sequence: &Sequence,
        root: &str,
    ) -> Result<Checklist, String> {
        let view = self.view_as_edited(wired);
        let records = self.records_as_edited(wired);
        let sources = InputSources::new(&view, &wired.shapes, &records);
        let deps = wired.status_deps(&sources);
        sequence_status(&deps, sequence, root, self.checks_trusted(wired))
    }

    /// Whether the editor may run checks here: the project is on the user's trust list.
    fn checks_trusted(&self, wired: &Wired) -> Trusted {
        let listed = self
            .cfg
            .trust
            .as_ref()
            .is_some_and(|list| list.is_trusted(&wired.project.root));
        match listed {
            true => Trusted::Yes,
            false => Trusted::No,
        }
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
