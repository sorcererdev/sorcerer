//! A medium tool's call, answered: the six tools turned into what the editor shows, and the
//! sentence the agent gets back.

use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;
use sorcerer_core::domain::generated_regions::generated_regions_line;
use sorcerer_core::domain::paths::forward_slashes;

use crate::domain::loopback_message::LoopbackReply;
use crate::domain::mediums::{Ask, ToolCall, tool_call_of};
use crate::domain::paths::{is_never_written, project_relative};
use crate::domain::placement::{QuestionOptions, ReplyKind, ReplyPlace, question_reply_text};
use crate::domain::task::{OpenQuestion, TaskState};
use crate::ports::editor::{Asked, TaskReply, Written};

use super::showing::{show_activity, show_waiting_for_the_answer};
use super::task_deps::{LiveTask, TaskDeps};

/// Answers one call of a medium tool (named without its prefix): what the agent's tool result
/// says. A call with arguments missing, or a path outside what the task may write, is an error
/// result naming why, so the agent can try again.
///
/// Example: `write_file` of `src/cancel_booking.py` that lands answers `written:
/// src/cancel_booking.py (in the editor, unsaved)`; one whose file the person edited since the
/// agent read it answers an error with the file's text now.
pub fn answer_tool_call(
    live: &LiveTask,
    name: &str,
    arguments: &Value,
    deps: &TaskDeps,
) -> LoopbackReply {
    let call = match tool_call_of(name, arguments) {
        Ok(call) => call,
        Err(why) => return LoopbackReply::error(why),
    };
    live.spoke();
    match call {
        ToolCall::Notify { text } => {
            live.told(&text);
            deps.editor.notify(&format!("lackey: {text}"));
            journaled(live, deps, "notify", &text, LoopbackReply::text("shown"))
        }
        ToolCall::Mark {
            file,
            line,
            text,
            severity,
        } => match readable(&file, deps) {
            Ok(path) => {
                deps.editor.mark(&live.id, &path, line, &text, severity);
                let entry = format!("{file}:{line} {text}");
                journaled(live, deps, "mark", &entry, LoopbackReply::text("marked"))
            }
            Err(why) => LoopbackReply::error(why),
        },
        ToolCall::Ghost { file, line, lines } => match readable(&file, deps) {
            Ok(path) => {
                deps.editor.ghost(&path, line, &lines);
                let entry = format!("{file}:{line}\n{}", lines.join("\n"));
                journaled(live, deps, "ghost", &entry, LoopbackReply::text("shown"))
            }
            Err(why) => LoopbackReply::error(why),
        },
        ToolCall::WriteFile { path, text } => write_file(live, &path, &text, deps),
        ToolCall::Note { title, text } => {
            live.told(&format!("{title}\n\n{text}"));
            let record = live.record();
            let reply = TaskReply {
                task: &record,
                title: &title,
                text: &text,
                kind: ReplyKind::Report,
                options: None,
            };
            match deps.editor.reply(&reply) {
                Ok(place) => {
                    let reply = LoopbackReply::text(placed_text(&place));
                    journaled(live, deps, "note", &format!("{title}\n\n{text}"), reply)
                }
                Err(why) => LoopbackReply::error(format!("the note was not written: {why}")),
            }
        }
        ToolCall::Ask(ask) => ask_the_person(live, &ask, deps),
    }
}

/// A `write_file`: the path checked, then landed in the editor. The first landing of a file
/// keeps its text before, for undo and the diff view.
fn write_file(live: &LiveTask, path: &str, text: &str, deps: &TaskDeps) -> LoopbackReply {
    let relative = match writable(path, deps) {
        Ok(relative) => relative,
        Err(why) => return LoopbackReply::error(why),
    };
    let shown = forward_slashes(&relative);
    match deps.editor.write_file(&live.id, &relative, text) {
        Written::Landed { before } => {
            let _ = deps
                .journal
                .keep_before(&live.id, &shown, before.as_deref());
            // the first landing decides: a file the task created stays new
            live.changed_file(&shown, before.is_none());
            let reply = LoopbackReply::text(written_text(&shown, text));
            journaled(live, deps, "write_file", &shown, reply)
        }
        Written::MovedOn { now } => {
            let why = format!(
                "refused: {shown} changed since you read it (the person's edits win). Its text now:\n{now}"
            );
            journaled(
                live,
                deps,
                "write_file refused",
                &shown,
                LoopbackReply::error(why),
            )
        }
        Written::Refused(why) => {
            let why = format!("refused: {shown}: {why}");
            journaled(
                live,
                deps,
                "write_file refused",
                &why,
                LoopbackReply::error(why.clone()),
            )
        }
    }
}

/// The answer to a landed write: where it landed, and spellbook's line when the file holds a
/// generated region.
///
/// Example: `written: src/cancel.py (in the editor, unsaved)`.
fn written_text(shown: &str, text: &str) -> String {
    let landed = format!("written: {shown} (in the editor, unsaved)");
    match generated_regions_line([text]) {
        Some(line) => format!("{landed}\n{line}"),
        None => landed,
    }
}

/// What the agent is told of where its note went.
///
/// Example: `note written: .sorcerer/notes/t3-rename-order.md`.
fn placed_text(place: &ReplyPlace) -> String {
    match place {
        ReplyPlace::Inline { .. } => "note written under the instruction, in its file".into(),
        ReplyPlace::Note { path } => format!("note written: {path}"),
        ReplyPlace::WaitsOnItsMark => "note shown to the person on the instruction's line".into(),
    }
}

/// A question of the agent's (R1, R3):
///
/// 0. One question waits at a time: while an earlier one of this run has no answer yet, a new
///    one is not put to the person. The agent is told so and to ask again once it is resumed,
///    so an answer always belongs to the one question the task waits on.
/// 1. Placed like any reply, by Jev: under the instruction or in the task's note
///    (`placed_question`).
/// 2. Kept on the task's record, so it outlives the run and the server; the task is `asking`.
/// 3. Put to the person and waited on, up to `ask_timeout_seconds` (120), with the session
///    alive: an answer within the wait is the call's result, and the question is closed.
/// 4. No answer yet: the agent is told to finish what does not depend on it and stop. The
///    question stays on the record, so the end of the turn parks the task `waiting`, and the
///    answer, whenever it comes, resumes the session.
///
/// Example: `ask("Rename the orders table too?")` answered `keep the table` within the wait
/// gives back `the person answered: keep the table`.
fn ask_the_person(live: &LiveTask, ask: &Ask, deps: &TaskDeps) -> LoopbackReply {
    if let Some(waits) = live.record().question {
        let entry = format!("{}\n→ not put: a question already waits", ask.question);
        let reply = LoopbackReply::text(a_question_already_waits_text(&waits));
        return journaled(live, deps, "ask", &entry, reply);
    }
    let question = placed_question(live, ask, deps);
    let asking = live.update(|record| {
        record.state = TaskState::Asking;
        record.question = Some(question.clone());
    });
    let _ = deps.tasks.append(&asking);
    show_waiting_for_the_answer(live, deps);
    let wait = Duration::from_secs(deps.config.ask_timeout_seconds);
    let asked = deps.editor.ask(&asking, &question, wait);
    let after = live.update(|record| {
        if record.state == TaskState::Asking {
            record.state = TaskState::Running;
        }
        if asked != Asked::NotYet {
            record.question = None;
        }
    });
    let _ = deps.tasks.append(&after);
    show_activity(live, "carrying on", deps);
    let (entry, reply) = match asked {
        Asked::Answered(answer) => (
            format!("{}\n→ {answer}", ask.question),
            format!("the person answered: {answer}"),
        ),
        Asked::NotYet => (
            format!("{}\n→ no answer yet", ask.question),
            no_answer_yet_text(),
        ),
        Asked::Dismissed => (format!("{}\n→ dismissed", ask.question), dismissed_text()),
    };
    journaled(live, deps, "ask", &entry, LoopbackReply::text(reply))
}

/// The question placed where the person reads it, and kept with where it went.
fn placed_question(live: &LiveTask, ask: &Ask, deps: &TaskDeps) -> OpenQuestion {
    let record = live.record();
    let options = QuestionOptions {
        options: ask.options.clone(),
        default: ask.default.clone(),
    };
    let text = question_reply_text(&ask.question);
    let reply = TaskReply {
        task: &record,
        title: &live.title,
        text: &text,
        kind: ReplyKind::Question,
        options: Some(&options),
    };
    let placed = deps.editor.reply(&reply).unwrap_or_default();
    OpenQuestion {
        id: question_id(live, deps),
        text: ask.question.trim().to_string(),
        options: ask.options.clone(),
        default: ask.default.clone(),
        placed,
    }
}

/// A question's id: the task's, and the moment it was asked, so no two questions of a task
/// (across its runs) share one.
///
/// Example: `t3f9a01c2-q1764183600123`.
pub(super) fn question_id(live: &LiveTask, deps: &TaskDeps) -> String {
    format!("{}-q{}", live.id, deps.clock.now().timestamp_millis())
}

/// What the agent is told when no answer came within the wait (R3).
fn no_answer_yet_text() -> String {
    "No answer yet. Finish what does not depend on it, then stop; you will be resumed with the answer.".into()
}

/// What the agent is told when it asks while its earlier question still waits.
fn a_question_already_waits_text(waits: &OpenQuestion) -> String {
    format!(
        "Not asked: your earlier question still waits for the person's answer, and one question waits at a time. It was: {}\nFinish what does not depend on either, then stop. You will be resumed with the answer; ask this one again then, if you still need it.",
        waits.text
    )
}

/// What the agent is told when the person dismissed its question.
fn dismissed_text() -> String {
    "The person dismissed the question: do not ask it again. Finish what you can without it, then stop.".into()
}

/// A path the agent may name in a mark or a ghost: inside the project and not fenced.
fn readable(written: &str, deps: &TaskDeps) -> Result<PathBuf, String> {
    let relative = project_relative(&deps.root, written)
        .ok_or_else(|| format!("{written} is not a path inside the project"))?;
    if !deps.fences.allows(&deps.root.join(&relative)) {
        return Err(format!("{written} is fenced: the task may not touch it"));
    }
    Ok(relative)
}

/// A path the agent may write: readable, and not one `library/never-written.toml` names
/// (`.sorcerer/`, `.git/`, an agent's or a shell's config), neither as written nor where it
/// leads once links are resolved: a write follows a link, so `.sorcerer/notes/answer.md ->
/// ../../.claude/settings.json` is refused.
fn writable(written: &str, deps: &TaskDeps) -> Result<PathBuf, String> {
    let relative = readable(written, deps)?;
    let resolved = deps.fences.relative(&deps.root.join(&relative));
    let lands_never_written = resolved.as_deref().is_none_or(is_never_written);
    if is_never_written(&relative) || lands_never_written {
        return Err(format!(
            "{written} is config a tool obeys or sorcerer's own: no task writes there"
        ));
    }
    Ok(relative)
}

/// Journals the entry and gives the reply back.
fn journaled(
    live: &LiveTask,
    deps: &TaskDeps,
    heading: &str,
    entry: &str,
    reply: LoopbackReply,
) -> LoopbackReply {
    let _ = deps.journal.write(&live.id, heading, entry);
    reply
}
