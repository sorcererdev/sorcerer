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
use crate::domain::placement::{QuestionOptions, ReplyKind, question_reply_text};
use crate::domain::session_spend::SessionSpend;
use crate::domain::status::{CommandVerdict, activity_of, command_activity};
use crate::domain::task::{OpenQuestion, TaskRecord, TaskState};
use crate::ports::agent::NextEvent;
use crate::ports::editor::{JournalEntry, TaskReply};

use super::finish::{Ending, NotContinued, finish_task};
use super::showing::{
    heard_from_the_agent, show_activity, show_composing, show_quiet_when_due, show_steps,
};
use super::start::StartedTask;
use super::task_deps::{LiveTask, TaskDeps};
use super::tool_calls::question_id;

/// How long one look at the agent waits before checking for a stop.
const LOOK: Duration = Duration::from_millis(200);

/// Without Jev, a final text this long or shorter, on one line, is a notification; longer is a
/// reply.
const SHORT_TEXT: usize = 200;

/// Follows the task until its turn ends, the agent ends, the person stops it, or its spend
/// reaches the task's cap, then finishes it (the record, the ledger, the done message) and
/// gives the record back.
///
/// The cap is lackey's to keep: `--max-budget-usd` knows nothing of a task's earlier runs and
/// did not stop a resumed run whose session was over it (measured). So the spend the stream
/// shows, added to what the task's earlier runs cost, stops the agent when it reaches
/// `budget_per_task`. A call on a model with no known price counts at the dearest known price,
/// so the cap may stop a task early but never late.
///
/// Example: an agent that reads `booking.py`, writes `cancel_booking.py` through `write_file`
/// and ends its turn at $0.71 moves the status line through `reading booking.py` and `writing
/// cancel_booking.py`, and finishes `done` at $0.71.
pub fn follow_task(started: StartedTask, deps: &TaskDeps) -> TaskRecord {
    let StartedTask { live, mut running } = started;
    show_activity(&live, "starting", deps);
    let mut anything_came = false;
    let ending = loop {
        if live.cancel.is_cancelled() {
            running.stop();
            break Ending::Stopped;
        }
        match running.next_event(LOOK) {
            NextEvent::Waiting => show_quiet_when_due(&live, deps),
            NextEvent::Ended => {
                break ended_with_no_result(&live, anything_came, running.error_output());
            }
            NextEvent::Event(AgentEvent::SessionGone) => break session_gone(&live),
            NextEvent::Event(AgentEvent::Finished(finished)) => {
                running.close_input();
                break Ending::Finished(finished);
            }
            NextEvent::Event(event) => {
                anything_came = true;
                saw(&live, &event, deps);
                if live.spent_so_far(&deps.prices).usd >= deps.config.budget_per_task {
                    running.stop();
                    break Ending::CapReached;
                }
            }
        }
    };
    if let Ending::Finished(finished) = &ending {
        post_final_text(&live, finished, deps);
    }
    finish_task(&live, ending, deps)
}

/// How a run ended whose agent ended with no result, having `said` this on its error output.
///
/// A resumed run that nothing at all came from never took its answer: `claude` prints its
/// first line (`system/init`) before it calls a model, so nothing was spent, and the task
/// waits on its question again. The same holds for the run of a task that was to carry an
/// earlier one on: nothing ran, so it is not charged what was left of its cap. Every other
/// run ended early.
fn ended_with_no_result(live: &LiveTask, anything_came: bool, said: String) -> Ending {
    match &live.answering {
        Some(question) if !anything_came => Ending::AnswerNotTaken {
            question: question.clone(),
            said,
        },
        None if !anything_came && begins_on_an_earlier_session(live) => {
            Ending::NotContinued(NotContinued::NothingCame { said })
        }
        _ => Ending::EndedEarly { said },
    }
}

/// How a run ended whose session `claude` said is gone: the answer's, or the session of the
/// earlier task this one was to carry on.
fn session_gone(live: &LiveTask) -> Ending {
    if begins_on_an_earlier_session(live) {
        Ending::NotContinued(NotContinued::SessionGone)
    } else {
        Ending::SessionGone
    }
}

/// Whether this is the first run of a task that carries an earlier one on (R12): it resumes a
/// session that is not its own yet, and answers no question.
fn begins_on_an_earlier_session(live: &LiveTask) -> bool {
    live.answering.is_none() && live.record().continues.is_some()
}

/// One thing the agent did: the session's id kept, a tool call shown on the status line and
/// journaled, its list of steps counted, its own words journaled. A command is journaled by
/// the permission tool, which every command goes through, so the journal never says `running
/// ls` for a command still waiting or denied.
fn saw(live: &LiveTask, event: &AgentEvent, deps: &TaskDeps) {
    heard_from_the_agent(live, deps);
    match event {
        AgentEvent::Started { session_id } => {
            let record = live.update(|record| in_session(record, session_id));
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
        AgentEvent::Thinking => show_activity(live, "thinking", deps),
        AgentEvent::Trouble { what } => show_activity(live, &trouble_text(what), deps),
        AgentEvent::Compacting => {
            // the summary does not hold the files' texts: a write needs a whole read again
            live.forget_seen_files();
            show_activity(live, &trouble_text("compacting the conversation"), deps);
        }
        AgentEvent::Composing { tool, path, lines } => {
            show_composing(live, tool, path, *lines, deps);
        }
        AgentEvent::Text { .. } | AgentEvent::Finished(_) | AgentEvent::SessionGone => {}
    }
}

/// What the line says while the agent waits on Claude: `waiting on Claude (retrying (attempt 2
/// of 10))`.
fn trouble_text(what: &str) -> String {
    format!("waiting on Claude ({what})")
}

/// Keeps the session's id on the record. A run that finds itself in another session than the
/// record's (not seen from `claude`, which keeps the id on resume) starts that session's count
/// of money from nothing: its total is not the earlier session's going on, and the difference
/// of the two would count too little.
fn in_session(record: &mut TaskRecord, session_id: &str) {
    if record
        .session_id
        .as_deref()
        .is_some_and(|known| known != session_id)
    {
        record.session_spend = SessionSpend::default();
    }
    record.session_id = Some(session_id.to_string());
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

/// One entry in the journal file, and the editor told of it (its view of the task shows the
/// last ones). Every entry the person would want to see live goes through here.
pub(super) fn journal(live: &LiveTask, heading: &str, text: &str, deps: &TaskDeps) {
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
///    nothing new is only journaled. A question parks the task on it; when the task already
///    waits on a question it asked with `ask`, the text is placed as a report beside it.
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
        // one question waits at a time: the task parks on the one it asked, and these last
        // words are placed for the person to read with it
        Some(FinalTextKind::Question) if live.record().question.is_some() => {
            post_reply(live, text, ReplyKind::Report, deps);
        }
        Some(FinalTextKind::Question) => park_on_the_question(live, text, deps),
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

/// A final text that asks (R8): placed as a question and kept on the record, so the task parks
/// `waiting` on it and the answer resumes the session, as a question asked with `ask` does.
fn park_on_the_question(live: &LiveTask, text: &str, deps: &TaskDeps) {
    let record = live.record();
    let options = QuestionOptions::default();
    let asked = question_reply_text(text);
    let reply = TaskReply {
        task: &record,
        title: &live.title,
        text: &asked,
        kind: ReplyKind::Question,
        options: Some(&options),
    };
    let question = OpenQuestion {
        id: question_id(live, deps),
        text: text.to_string(),
        options: Vec::new(),
        default: None,
        placed: deps.editor.reply(&reply).unwrap_or_default(),
    };
    let asking = live.update(|record| record.question = Some(question.clone()));
    let _ = deps.editor.ask(&asking, &question, Duration::ZERO);
    journal(live, "question (final text)", text, deps);
}

/// The final text sent to the editor to be placed, and journaled.
fn post_reply(live: &LiveTask, text: &str, kind: ReplyKind, deps: &TaskDeps) {
    let record = live.record();
    let reply = TaskReply {
        task: &record,
        title: &live.title,
        text,
        kind,
        options: None,
    };
    let _ = deps.editor.reply(&reply);
    journal(live, &format!("{} (final text)", kind.word()), text, deps);
}

/// The task's state once its turn ended: a turn that ended well with a question still open on
/// the record is `waiting` for the answer, not `done`.
pub(super) fn state_after(ending: &Ending, record: &TaskRecord) -> TaskState {
    match ending {
        Ending::Finished(finished) if !finished.is_error && record.question.is_some() => {
            TaskState::Waiting
        }
        Ending::Finished(finished) if !finished.is_error => TaskState::Done,
        Ending::Finished(_) | Ending::EndedEarly { .. } => TaskState::Failed,
        Ending::AnswerNotTaken { .. } => TaskState::Waiting,
        Ending::Stopped | Ending::CapReached => TaskState::Stopped,
        Ending::SessionGone => TaskState::Done,
        Ending::NotContinued(_) => TaskState::Failed,
    }
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;

    use super::*;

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
                placed: Default::default(),
            }),
            ..plain.clone()
        };
        assert_eq!(state_after(&finished(false), &asked), TaskState::Waiting);
        assert_eq!(state_after(&finished(false), &plain), TaskState::Done);
        assert_eq!(state_after(&finished(true), &asked), TaskState::Failed);
        assert_eq!(state_after(&Ending::Stopped, &asked), TaskState::Stopped);
    }
}
