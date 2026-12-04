//! Following a running task: what the agent does becomes the status line and the journal, its
//! final text is posted when it used no medium, and the end of its turn (or a stop) finishes it.

use std::time::Duration;

use serde_json::Value;

use crate::domain::agent_event::{AgentEvent, Finished};
use crate::domain::mediums::is_a_medium;
use crate::domain::status::{CommandVerdict, activity_of, command_activity};
use crate::domain::task::{TaskRecord, TaskState};
use crate::ports::agent::NextEvent;
use crate::ports::editor::JournalEntry;

use super::finish::{Ending, finish_task};
use super::showing::{heard_from_the_agent, show_activity, show_quiet_when_due, show_steps};
use super::start::StartedTask;
use super::task_deps::{LiveTask, TaskDeps};

/// How long one look at the agent waits before checking for a stop.
const LOOK: Duration = Duration::from_millis(200);

/// A final text this long or shorter, on one line, is a notification; longer is a note.
const SHORT_TEXT: usize = 200;

/// Follows the task until its turn ends, the agent ends, the person stops it, or its spend
/// reaches the task's cap, then finishes it (the record, the ledger, the done message) and
/// gives the record back.
///
/// The cap is lackey's to keep: `--max-budget-usd` knows nothing of a task's earlier runs and
/// did not stop a resumed run whose session was over it (measured). So the spend the stream
/// shows, added to what the task's earlier runs cost, stops the agent when it reaches
/// `budget_per_task`.
///
/// Example: an agent that reads `booking.py`, writes `cancel_booking.py` through `write_file`
/// and ends its turn at $0.71 moves the status line through `reading booking.py` and `writing
/// cancel_booking.py`, and finishes `done` at $0.71.
pub fn follow_task(started: StartedTask, deps: &TaskDeps) -> TaskRecord {
    let StartedTask { live, mut running } = started;
    show_activity(&live, "starting", deps);
    let ending = loop {
        if live.cancel.is_cancelled() {
            running.stop();
            break Ending::Stopped;
        }
        match running.next_event(LOOK) {
            NextEvent::Waiting => show_quiet_when_due(&live, deps),
            NextEvent::Ended => break Ending::EndedEarly,
            NextEvent::Event(AgentEvent::SessionGone) => break Ending::SessionGone,
            NextEvent::Event(AgentEvent::Finished(finished)) => {
                running.close_input();
                break Ending::Finished(finished);
            }
            NextEvent::Event(event) => {
                saw(&live, &event, deps);
                if live.spent_so_far(deps.price_of) >= deps.config.budget_per_task {
                    running.stop();
                    break Ending::CapReached;
                }
            }
        }
    };
    if let Ending::Finished(finished) = &ending {
        post_what_it_said_unheard(&live, finished, deps);
    }
    finish_task(&live, ending, deps)
}

/// One thing the agent did: the session's id kept, a tool call shown on the status line and
/// journaled, its list of steps counted, its own words journaled. A command is journaled by
/// the permission tool, which every command goes through, so the journal never says `running
/// ls` for a command still waiting or denied.
fn saw(live: &LiveTask, event: &AgentEvent, deps: &TaskDeps) {
    heard_from_the_agent(live, deps);
    match event {
        AgentEvent::Started { session_id } => {
            let record = live.update(|record| record.session_id = Some(session_id.clone()));
            let _ = deps.tasks.append(&record);
        }
        AgentEvent::ToolUse {
            name,
            input,
            parent,
        } => saw_tool_use(live, name, input, parent.as_deref(), deps),
        AgentEvent::Plan { steps } => {
            for ticked in show_steps(live, steps.clone(), deps) {
                journal(live, "step done", &ticked.text, deps);
            }
        }
        AgentEvent::Text { text, parent: None } => journal(live, "said", text, deps),
        AgentEvent::Used {
            message_id,
            model,
            usage,
        } => live.used(message_id, model, *usage),
        AgentEvent::Text { .. } | AgentEvent::Finished(_) | AgentEvent::SessionGone => {}
    }
}

/// A tool call: shown on the status line, and journaled unless it is a command.
fn saw_tool_use(live: &LiveTask, name: &str, input: &Value, parent: Option<&str>, deps: &TaskDeps) {
    if is_a_medium(name) {
        live.spoke();
    }
    let command = input["command"].as_str().unwrap_or_default();
    let verdict = live.take_command_verdict(command);
    // the question was asked before the stream showed the call: the status line already
    // says `waiting for you`, and the call must not overwrite it with `until allowed`
    let asked_first = verdict == Some(CommandVerdict::Waiting) && !command.is_empty();
    let activity = match verdict {
        Some(verdict) if !command.is_empty() => command_activity(command, verdict),
        _ => activity_of(name, input, parent, &deps.root),
    };
    if !asked_first {
        show_activity(live, &activity, deps);
    }
    // a command's lines are the permission tool's: waiting, then the answer
    if command.is_empty() {
        journal(live, "tool", &activity, deps);
    }
}

/// One entry in the journal file, and the editor told of it.
fn journal(live: &LiveTask, heading: &str, text: &str, deps: &TaskDeps) {
    let _ = deps.journal.write(&live.id, heading, text);
    deps.editor.journal_entry(
        &live.id,
        &JournalEntry {
            heading: heading.to_string(),
            text: text.to_string(),
        },
    );
}

/// When the agent ended its turn without a medium, its final text is posted: a notification
/// when short, a note when not, so nothing it decided to say is lost in a stream nobody reads.
fn post_what_it_said_unheard(live: &LiveTask, finished: &Finished, deps: &TaskDeps) {
    let text = finished.text.trim();
    if live.has_spoken() || text.is_empty() || finished.is_error {
        return;
    }
    if text.chars().count() <= SHORT_TEXT && !text.contains('\n') {
        deps.editor.notify(&format!("lackey: {text}"));
        let _ = deps.journal.write(&live.id, "notify (final text)", text);
    } else {
        let _ = deps.editor.note(&live.id, &live.title, text);
        let _ = deps.journal.write(&live.id, "note (final text)", text);
    }
}

/// The task's state once its turn ended: a turn that ended well with a question still open on
/// the record is `waiting` for the answer, not `done`.
pub(super) fn state_after(ending: &Ending, record: &TaskRecord) -> TaskState {
    match ending {
        Ending::Finished(finished) if !finished.is_error && record.question.is_some() => {
            TaskState::Waiting
        }
        Ending::Finished(finished) if !finished.is_error => TaskState::Done,
        Ending::Finished(_) | Ending::EndedEarly => TaskState::Failed,
        Ending::Stopped | Ending::CapReached => TaskState::Stopped,
        Ending::SessionGone => TaskState::Done,
    }
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;

    use super::*;
    use crate::domain::task::OpenQuestion;

    fn finished(is_error: bool) -> Ending {
        Ending::Finished(Finished {
            cost: None,
            session_id: Some("s1".into()),
            is_error,
            text: String::new(),
            turns: 1,
        })
    }

    #[test]
    fn a_turn_that_ends_with_its_question_open_parks_the_task_waiting() {
        let started = DateTime::from_timestamp(0, 0).unwrap();
        let plain = TaskRecord::started("t", "do it", "a.txt", 1, started);
        let asked = TaskRecord {
            question: Some(OpenQuestion {
                id: "q1".into(),
                text: "Rename the table too?".into(),
                options: Vec::new(),
                default: None,
            }),
            ..plain.clone()
        };
        assert_eq!(state_after(&finished(false), &asked), TaskState::Waiting);
        assert_eq!(state_after(&finished(false), &plain), TaskState::Done);
        assert_eq!(state_after(&finished(true), &asked), TaskState::Failed);
        assert_eq!(state_after(&Ending::Stopped, &asked), TaskState::Stopped);
    }
}
