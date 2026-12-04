//! Following a running task: what the agent does becomes the status line and the journal, its
//! final text is sorted by Jev and placed (R8), and the end of its turn (or a stop) finishes it.

use std::time::Duration;

use serde_json::Value;

use crate::domain::agent_event::{AgentEvent, Finished};
use crate::domain::budget::{spent_today, triage_allows, triage_spent_today};
use crate::domain::final_text::{
    FinalTextKind, ends_in_a_question, final_text_kind_of, final_text_question,
};
use crate::domain::jev_window::JevWindow;
use crate::domain::mediums::is_a_medium;
use crate::domain::placement::ReplyKind;
use crate::domain::status::{CommandVerdict, activity_of, command_activity};
use crate::domain::task::{TaskRecord, TaskState};
use crate::ports::agent::NextEvent;
use crate::ports::editor::{JournalEntry, TaskReply};

use super::finish::{Ending, finish_task};
use super::showing::{heard_from_the_agent, show_activity, show_quiet_when_due, show_steps};
use super::start::StartedTask;
use super::task_deps::{LiveTask, TaskDeps};

/// How long one look at the agent waits before checking for a stop.
const LOOK: Duration = Duration::from_millis(200);

/// Without Jev, a final text this long or shorter, on one line, is a notification; longer is a
/// reply.
const SHORT_TEXT: usize = 200;

/// Follows the task until its turn ends, the agent ends, or the person stops it, then
/// finishes it (the record, the ledger, the done message) and gives the record back.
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
            NextEvent::Event(AgentEvent::Finished(finished)) => {
                running.close_input();
                break Ending::Finished(finished);
            }
            NextEvent::Event(event) => saw(&live, &event, deps),
        }
    };
    if let Ending::Finished(finished) = &ending {
        post_final_text(&live, finished, deps);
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
        AgentEvent::Text { .. } | AgentEvent::Finished(_) => {}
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

/// The agent's final text, so nothing it decided to say is lost (R8):
///
/// 1. Jev sorts it (`final_text_kind`): a question or a report is placed like any reply, and
///    nothing new is only journaled.
/// 2. Without Jev's answer, the rule without a model: posted when the turn used no medium (a
///    notification when short, else a reply), and kept as a question when it ends in `?`.
///
/// Example: after `notify: renamed 16 files`, the final text `Rename the table too?` is placed
/// as a question, whether Jev says so or the `?` does.
fn post_final_text(live: &LiveTask, finished: &Finished, deps: &TaskDeps) {
    let text = finished.text.trim();
    if text.is_empty() || finished.is_error {
        return;
    }
    match sorted_by_jev(live, text, deps).or_else(|| sorted_without_jev(live, text)) {
        Some(FinalTextKind::Question) => post_reply(live, text, ReplyKind::Question, deps),
        Some(FinalTextKind::Report) => post_reply(live, text, ReplyKind::Report, deps),
        Some(FinalTextKind::Nothing) => journal(live, "nothing new (final text)", text, deps),
        None => {
            deps.editor.notify(&format!("lackey: {text}"));
            journal(live, "notify (final text)", text, deps);
        }
    }
}

/// Jev's word on the final text, when Jev is there and its cap and the day's allow a call.
fn sorted_by_jev(live: &LiveTask, text: &str, deps: &TaskDeps) -> Option<FinalTextKind> {
    let decider = deps.decider.as_ref()?;
    let errands = deps.ledger.read().map(|rows| rows.errands).ok()?;
    let (now, offset) = (deps.clock.now(), deps.clock.offset());
    let affordable = triage_allows(
        triage_spent_today(&errands, now, offset),
        spent_today(&errands, now, offset),
        &deps.config,
    );
    if !affordable {
        return None;
    }
    let question = final_text_question(text, &live.told_so_far());
    match decider.ask(&[question], &live.cancel) {
        Ok(answers) => answers.first().and_then(final_text_kind_of),
        Err(error) => {
            if JevWindow::of_failure(&error) == JevWindow::Exceeded {
                journal(live, FINAL_TEXT_TOO_LARGE, &error.to_string(), deps);
            }
            None
        }
    }
}

/// The journal's heading when the final text, with what the turn told, is larger than Jev can
/// read: it is sorted by the rule without Jev instead, and nothing is cut to make it fit.
const FINAL_TEXT_TOO_LARGE: &str = "final text larger than Jev can read; sorted without Jev";

/// The rule without Jev: a text that ends in `?` is a question; one the turn did not cover
/// with a medium is posted, a notification when short and on one line (`None`), else a report;
/// anything else was said already.
fn sorted_without_jev(live: &LiveTask, text: &str) -> Option<FinalTextKind> {
    let short = text.chars().count() <= SHORT_TEXT && !text.contains('\n');
    match (ends_in_a_question(text), live.has_spoken(), short) {
        (true, _, _) => Some(FinalTextKind::Question),
        (false, true, _) => Some(FinalTextKind::Nothing),
        (false, false, true) => None,
        (false, false, false) => Some(FinalTextKind::Report),
    }
}

/// The final text sent to the editor to be placed, and journaled.
fn post_reply(live: &LiveTask, text: &str, kind: ReplyKind, deps: &TaskDeps) {
    let record = live.record();
    let reply = TaskReply {
        task: &record,
        title: &live.title,
        text,
        kind,
    };
    let _ = deps.editor.reply(&reply);
    journal(live, &format!("{} (final text)", kind.word()), text, deps);
}

/// The task's state once its turn ended.
pub(super) fn state_after(ending: &Ending) -> TaskState {
    match ending {
        Ending::Finished(finished) if !finished.is_error => TaskState::Done,
        Ending::Finished(_) | Ending::EndedEarly => TaskState::Failed,
        Ending::Stopped => TaskState::Stopped,
    }
}
