//! Finishing a task: its record, its errand in the ledger, the done message and its marks.

use sorcerer_core::domain::errand::Errand;

use crate::domain::agent_event::Finished;
use crate::domain::config::PRODUCT;
use crate::domain::log_text::{
    answer_not_taken_text, cap_spent_text, done_text, first_line_said, not_continued_text,
    session_gone_text,
};
use crate::domain::session_spend::{RunCost, SessionSpend};
use crate::domain::task::{OpenQuestion, TaskRecord};
use crate::domain::token_cost::{Pricing, Spend};

use super::follow::state_after;
use super::task_deps::{LiveTask, TaskDeps};

/// How a task's turn ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Ending {
    /// The agent reported the end of its turn.
    Finished(Finished),
    /// The agent ended without reporting one; `said` is what it wrote on its error output.
    EndedEarly { said: String },
    /// A resumed run ended before anything came from the agent: the answer never reached it
    /// and nothing was spent, so the task waits on `question` again. A gone session that
    /// `claude` words in a way lackey does not know ends here, with claude's words in `said`.
    AnswerNotTaken {
        question: OpenQuestion,
        said: String,
    },
    /// The person stopped it.
    Stopped,
    /// Lackey stopped it: its spend over all its runs reached the task's cap.
    CapReached,
    /// The session it was to resume is gone, so nothing ran; the answer is offered as a new
    /// task instead.
    SessionGone,
    /// A task that was to carry an earlier one on (R12) got nothing from the agent on that
    /// task's session: nothing ran and nothing was spent. The task is `failed`, and the person
    /// is told to do the instruction as a new task.
    NotContinued(NotContinued),
}

/// Why a task could not carry the earlier task on.
#[derive(Debug, Clone, PartialEq)]
pub enum NotContinued {
    /// `claude` said the earlier task's session is gone.
    SessionGone,
    /// The agent ended before anything came from it; `said` is what it wrote on its error
    /// output. A gone session that `claude` words in a way lackey does not know ends here.
    NothingCame { said: String },
}

/// The note on a task whose session was gone when its answer came, or when it was to carry
/// that session's task on.
pub const SESSION_GONE_NOTE: &str = "session gone";

/// How the note starts on a task whose answer the agent never took; what the agent said
/// follows it.
pub const ANSWER_NOT_TAKEN_NOTE: &str = "answer not taken";

/// How the note starts on a task that got nothing from the agent on the session it was to
/// carry on; what the agent said follows it.
pub const NOT_CONTINUED_NOTE: &str = "not continued";

/// What an early end is noted as, before what the agent said.
const ENDED_EARLY_NOTE: &str = "the agent ended without finishing its turn";

/// The ledger's verb for a task.
pub const TASK_VERB: &str = "task";

/// Records the end of the task's run, its errand and tells the editor.
///
/// 1. The record: the state (`done`, `failed`, `stopped`, `waiting`; `kept` or `undone` when
///    the person settled every file while it waited and the run wrote none), the end time, the turns and the
///    cost, each added to what the task's earlier runs spent and took. The run's cost comes
///    from claude's report, which is the whole session's so far (`run_cost`). A stopped run is
///    charged what its stream showed (the tokens of the calls seen, at the model's price, or at
///    the dearest known price for a model with none); one that showed none, one that ended
///    early, and a result without a cost are charged what was left of the cap, as every call
///    the suite cannot see the end of is. A run whose stream showed a model with no known price
///    is charged at least that high count, whatever claude reported, and the record keeps that
///    it was counted high (`pricing`). A run that never took
///    its answer is charged nothing, and its question is put back. A run that was to carry an
///    earlier task on and got nothing from the agent is charged nothing either.
/// 2. The ledger: one errand for this run, product `lackey`, verb `task`, at the run's cost, so
///    the rows of a task's runs add up to its record.
/// 3. The editor: the done message and the marks on the files it changed.
///
/// Example: a task whose first run reported $0.0032 and whose resumed run reports $0.0040
/// ends with $0.0040 on its record and two ledger rows, $0.0032 and $0.0008.
pub fn finish_task(live: &LiveTask, ending: Ending, deps: &TaskDeps) -> TaskRecord {
    let now = deps.clock.now();
    let run = run_cost(live, &ending, deps);
    let record = live.update(|record| {
        record.state = record.ends_in(state_after(&ending, record));
        record.ended = Some(now);
        record.seconds_run += live.run_seconds(now).round() as u64;
        record.cost_usd += run.cost;
        record.session_spend = run.spend;
        record.pricing = record.pricing.and(run.pricing);
        match &ending {
            Ending::Finished(finished) => {
                record.turns += finished.turns;
                record.session_id = finished.session_id.clone().or(record.session_id.take());
                if finished.is_error {
                    record.note = Some(first_line(&finished.text));
                }
            }
            Ending::EndedEarly { said } => {
                record.note = Some(noted_with(ENDED_EARLY_NOTE, said));
            }
            Ending::AnswerNotTaken { question, said } => {
                record.question = Some(question.clone());
                record.note = Some(noted_with(ANSWER_NOT_TAKEN_NOTE, said));
            }
            Ending::SessionGone | Ending::NotContinued(NotContinued::SessionGone) => {
                record.note = Some(SESSION_GONE_NOTE.into());
            }
            Ending::NotContinued(NotContinued::NothingCame { said }) => {
                record.note = Some(noted_with(NOT_CONTINUED_NOTE, said));
            }
            Ending::Stopped | Ending::CapReached => {}
        }
    });
    let _ = deps.tasks.append(&record);
    let _ = deps.ledger.append(&errand_of(
        &record,
        run.cost,
        live.run_seconds(now),
        &deps.config.model,
    ));
    let not_saved = deps.editor.files_not_saved(&record);
    let done = match &ending {
        Ending::CapReached => cap_spent_text(&record, deps.config.budget_per_task, not_saved),
        Ending::SessionGone => session_gone_text(),
        Ending::AnswerNotTaken { said, .. } => answer_not_taken_text(said),
        Ending::NotContinued(NotContinued::SessionGone) => {
            not_continued_text("its session is gone")
        }
        Ending::NotContinued(NotContinued::NothingCame { said }) => not_continued_text(said),
        _ => done_text(&record, live.run_seconds(now), not_saved),
    };
    let _ = deps.journal.write(&record.id, "end", &done);
    deps.editor.finished(&record, &done);
    record
}

/// What this run cost, the session's spend after it, and how the stream's calls were priced.
struct ThisRun {
    cost: f64,
    spend: SessionSpend,
    pricing: Pricing,
}

/// What this run cost: claude's report when the run ended with one (at least the stream's high
/// count, when a model had no known price), else the stream's estimate for a stop, else what
/// was left of the cap.
fn run_cost(live: &LiveTask, ending: &Ending, deps: &TaskDeps) -> ThisRun {
    let before = live.record();
    let cap_left = (deps.config.budget_per_task - before.cost_usd).max(0.0);
    let spend = before.session_spend;
    let seen = live.cost_seen(&deps.prices);
    let RunCost { cost, spend } = match (ending, seen) {
        (
            Ending::Finished(Finished {
                cost: Some(reported),
                ..
            }),
            Some(Spend {
                usd,
                pricing: Pricing::UnknownCountedHigh,
            }),
        ) => spend.reported_at_least(*reported, usd),
        (
            Ending::Finished(Finished {
                cost: Some(reported),
                ..
            }),
            _,
        ) => spend.reported(*reported),
        (Ending::Finished(_) | Ending::EndedEarly { .. }, _) => spend.estimated(cap_left),
        (Ending::Stopped | Ending::CapReached, _) => {
            spend.estimated(seen.map_or(cap_left, |seen| seen.usd))
        }
        (Ending::SessionGone | Ending::AnswerNotTaken { .. } | Ending::NotContinued(_), _) => {
            spend.estimated(0.0)
        }
    };
    ThisRun {
        cost,
        spend,
        pricing: seen.map_or(Pricing::Known, |seen| seen.pricing),
    }
}

fn errand_of(record: &TaskRecord, run_cost: f64, run_seconds: f64, model: &str) -> Errand {
    Errand {
        at: record.ended.unwrap_or(record.started),
        product: PRODUCT.into(),
        verb: TASK_VERB.into(),
        model: model.into(),
        provider: "claude".into(),
        cost_usd: Some(run_cost),
        input_tokens: 0,
        output_tokens: 0,
        seconds: run_seconds,
        ok: record.state == crate::domain::task::TaskState::Done,
        note: record.note.clone(),
    }
}

/// The note, and after it what the agent said on its way out (its first line), when it said
/// anything: `the agent ended without finishing its turn: Not logged in`.
fn noted_with(note: &str, said: &str) -> String {
    let said = first_line_said(said);
    if said.is_empty() {
        note.to_string()
    } else {
        format!("{note}: {said}")
    }
}

fn first_line(text: &str) -> String {
    text.lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(200)
        .collect()
}
