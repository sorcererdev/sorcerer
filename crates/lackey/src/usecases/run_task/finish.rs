//! Finishing a task: its record, its errand in the ledger, the done message and its marks.

use sorcerer_core::domain::errand::Errand;

use crate::domain::agent_event::Finished;
use crate::domain::config::PRODUCT;
use crate::domain::log_text::{cap_spent_text, done_text, session_gone_text};
use crate::domain::session_spend::RunCost;
use crate::domain::task::TaskRecord;

use super::follow::state_after;
use super::task_deps::{LiveTask, TaskDeps};

/// How a task's turn ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Ending {
    /// The agent reported the end of its turn.
    Finished(Finished),
    /// The agent ended without reporting one.
    EndedEarly,
    /// The person stopped it.
    Stopped,
    /// Lackey stopped it: its spend over all its runs reached the task's cap.
    CapReached,
    /// The session it was to resume is gone, so nothing ran; the answer is offered as a new
    /// task instead.
    SessionGone,
}

/// The note on a task whose session was gone when its answer came.
pub const SESSION_GONE_NOTE: &str = "session gone";

/// The ledger's verb for a task.
pub const TASK_VERB: &str = "task";

/// Records the end of the task's run, its errand and tells the editor.
///
/// 1. The record: the state (`done`, `failed`, `stopped`), the end time, the turns and the
///    cost, each added to what the task's earlier runs spent and took. The run's cost comes
///    from claude's report, which is the whole session's so far (`run_cost`). A stopped run is
///    charged what its stream showed (the tokens of the calls seen, at the model's price); one
///    that showed none, one that ended early, and a result without a cost are charged what was
///    left of the cap, as every call the suite cannot see the end of is.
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
        record.state = state_after(&ending, record);
        record.ended = Some(now);
        record.cost_usd += run.cost;
        record.session_spend = run.spend;
        match &ending {
            Ending::Finished(finished) => {
                record.turns += finished.turns;
                record.session_id = finished.session_id.clone().or(record.session_id.take());
                if finished.is_error {
                    record.note = Some(first_line(&finished.text));
                }
            }
            Ending::EndedEarly => {
                record.note = Some("the agent ended without finishing its turn".into());
            }
            Ending::SessionGone => record.note = Some(SESSION_GONE_NOTE.into()),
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
    let done = match ending {
        Ending::CapReached => cap_spent_text(&record, deps.config.budget_per_task, not_saved),
        Ending::SessionGone => session_gone_text(),
        _ => done_text(&record, live.run_seconds(now), not_saved),
    };
    let _ = deps.journal.write(&record.id, "end", &done);
    deps.editor.finished(&record, &done);
    record
}

/// What this run cost and the session's spend after it: claude's report when the run ended with
/// one, else the stream's estimate for a stop, else what was left of the cap.
fn run_cost(live: &LiveTask, ending: &Ending, deps: &TaskDeps) -> RunCost {
    let before = live.record();
    let cap_left = (deps.config.budget_per_task - before.cost_usd).max(0.0);
    let spend = before.session_spend;
    match ending {
        Ending::Finished(Finished {
            cost: Some(reported),
            ..
        }) => spend.reported(*reported),
        Ending::Finished(_) | Ending::EndedEarly => spend.estimated(cap_left),
        Ending::Stopped | Ending::CapReached => {
            spend.estimated(live.cost_seen(deps.price_of).unwrap_or(cap_left))
        }
        Ending::SessionGone => spend.estimated(0.0),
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

fn first_line(text: &str) -> String {
    text.lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(200)
        .collect()
}
