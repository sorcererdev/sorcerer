//! A medium tool's call, answered: the seven tools turned into what the editor shows, and the
//! sentence the agent gets back.

use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;
use sorcerer_core::domain::generated_regions::generated_regions_line;
use sorcerer_core::domain::paths::forward_slashes;

use crate::domain::exact_edit::{EditMissed, with_one_replaced};
use crate::domain::file_now::FileNow;
use crate::domain::loopback_message::LoopbackReply;
use crate::domain::mediums::{Ask, ToolCall, tool_call_of};
use crate::domain::paths::{is_never_written, project_relative};
use crate::domain::placement::{QuestionOptions, ReplyKind, ReplyPlace, question_reply_text};
use crate::domain::prompt::WritesLand;
use crate::domain::seen_files::Seen;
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
/// agent read it answers an error with the file's text now, and so does one over a file the agent
/// has not read whole in this run.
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
        ToolCall::EditFile { path, old, new } => edit_file(live, &path, &old, &new, deps),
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

/// A `write_file`, which replaces a file's whole text:
///
/// 1. the path checked (`Target::writable`);
/// 2. refused when the file exists and the agent has not seen all of its text now in this run
///    (`why_a_write_may_not_land`): bug #16, a task that had read 16 of 161 lines wrote
///    `PLACEHOLDER` over them;
/// 3. landed through the editor (`land`), which refuses it if the file changed since step 2;
///    the agent wrote the whole text, so it has seen it.
fn write_file(live: &LiveTask, path: &str, text: &str, deps: &TaskDeps) -> LoopbackReply {
    let target = match Target::writable(path, deps) {
        Ok(target) => target,
        Err(why) => return LoopbackReply::error(why),
    };
    let now = deps.editor.file_now(&target.relative);
    if let Some(why) = why_a_write_may_not_land(live, &target, &now) {
        return refused(live, deps, "write_file refused", why);
    }
    land(live, deps, &target, Landing::whole(text, &now))
}

/// Why a `write_file` over the file as it is `now` may not land, as the agent is told it; `None`
/// when it may. A new file may always be written. An existing one may be only when the agent
/// has seen all of its text now in this run: by a whole `Read` of its own, or by writing that
/// text itself. Nothing else counts, not even the text a refusal hands over: claude can cut a
/// long tool result, so the agent may not have had all of it. A file that is not UTF-8 text is
/// never written.
///
/// Example: a 161-line file the agent read 16 lines of answers `not_seen_whole_text` with its
/// text now.
fn why_a_write_may_not_land(live: &LiveTask, target: &Target, now: &FileNow) -> Option<String> {
    let shown = &target.shown;
    let current = match now {
        FileNow::Absent => return None,
        FileNow::Unreadable(why) => return Some(unreadable_text(shown, why)),
        FileNow::Text(current) => current,
    };
    match live.has_seen_whole(shown, current) {
        Seen::Whole => None,
        Seen::WholeBeforeItChanged => {
            Some(with_the_text_now(&changed_since_seen_text(shown), current))
        }
        Seen::NotWhole => Some(with_the_text_now(&not_seen_whole_text(shown), current)),
    }
}

/// An `edit_file`: `old`, found exactly once in the file's text now, replaced by `new`, and the
/// result landed as a `write_file` lands (undo, the text before, "moved on" and the journal
/// alike). It needs no read of the whole file, so it is the way to change a file too long to
/// `Read` whole; a file the agent had seen whole stays seen whole.
///
/// Example: `old` that is in the file 3 times answers `refused: src/a.txt: the text to replace is
/// in the file 3 times; give enough of it to be found once`.
fn edit_file(live: &LiveTask, path: &str, old: &str, new: &str, deps: &TaskDeps) -> LoopbackReply {
    let target = match Target::writable(path, deps) {
        Ok(target) => target,
        Err(why) => return LoopbackReply::error(why),
    };
    let now = deps.editor.file_now(&target.relative);
    match edited_text(&target, &now, old, new) {
        Ok(text) => {
            let seen = seen_once_edited(live, &target, &now);
            land(live, deps, &target, Landing::part(&text, &now, seen))
        }
        Err(why) => refused(live, deps, "edit_file refused", why),
    }
}

/// The file's text with the edit made, or why it cannot be, as the agent is told it: there is
/// no such file, it is not UTF-8 text (never pointed at `write_file`), or `old` is not in it
/// exactly once.
fn edited_text(target: &Target, now: &FileNow, old: &str, new: &str) -> Result<String, String> {
    let shown = &target.shown;
    let current = match now {
        FileNow::Text(current) => current,
        FileNow::Absent => {
            return Err(format!(
                "refused: {shown}: {}",
                EditMissed::NoSuchFile.text()
            ));
        }
        FileNow::Unreadable(why) => return Err(unreadable_text(shown, why)),
    };
    with_one_replaced(current, old, new)
        .map_err(|missed| format!("refused: {shown}: {}", missed.text()))
}

/// Whether the agent will have seen all of a file once its edit lands: only when it had seen
/// all of the text the edit changes.
fn seen_once_edited(live: &LiveTask, target: &Target, now: &FileNow) -> SeenOnceLanded {
    let seen = now
        .text()
        .map(|current| live.has_seen_whole(&target.shown, current));
    match seen {
        Some(Seen::Whole) => SeenOnceLanded::All,
        _ => SeenOnceLanded::NotAll,
    }
}

/// A file a medium writes: relative to the root, and as the agent is told it (with `/`).
struct Target {
    relative: PathBuf,
    shown: String,
}

impl Target {
    /// The file at `path`, when the task may write it (`writable`); else why not.
    fn writable(path: &str, deps: &TaskDeps) -> Result<Target, String> {
        let relative = writable(path, deps)?;
        let shown = forward_slashes(&relative);
        Ok(Target { relative, shown })
    }
}

/// Whether the agent has seen all of a file's text once a new text lands in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SeenOnceLanded {
    All,
    NotAll,
}

/// A file's new text on its way to the editor: the medium that made it, the file as the medium
/// found it (the editor refuses the landing when it is no longer so), and whether the agent will
/// have seen all of the file once it lands.
struct Landing<'a> {
    medium: &'static str,
    text: &'a str,
    expected: &'a FileNow,
    seen_once_landed: SeenOnceLanded,
}

impl<'a> Landing<'a> {
    /// A `write_file`'s text: the agent wrote all of it.
    fn whole(text: &'a str, expected: &'a FileNow) -> Landing<'a> {
        Landing {
            medium: "write_file",
            text,
            expected,
            seen_once_landed: SeenOnceLanded::All,
        }
    }

    /// An `edit_file`'s text.
    fn part(text: &'a str, expected: &'a FileNow, seen_once_landed: SeenOnceLanded) -> Landing<'a> {
        Landing {
            medium: "edit_file",
            text,
            expected,
            seen_once_landed,
        }
    }
}

/// A new text landed in the editor. The first landing of a file keeps its text before, for undo
/// and the diff view. What landed (the editor may keep its own line endings, or a question of
/// the task's) counts as seen when the agent had all of it.
fn land(live: &LiveTask, deps: &TaskDeps, target: &Target, landing: Landing) -> LoopbackReply {
    let shown = &target.shown;
    let refused_heading = format!("{} refused", landing.medium);
    let written =
        deps.editor
            .write_file(&live.id, &target.relative, landing.text, landing.expected);
    match written {
        Written::Landed { before, after } => {
            let _ = deps.journal.keep_before(&live.id, shown, before.as_deref());
            // the first landing decides: a file the task created stays new
            live.changed_file(shown, before.is_none());
            if landing.seen_once_landed == SeenOnceLanded::All {
                live.wrote(shown, &after);
            }
            let reply =
                LoopbackReply::text(written_text(shown, landing.text, deps.editor.writes_land()));
            journaled(live, deps, landing.medium, shown, reply)
        }
        Written::MovedOn { now } => {
            let why = with_the_text_now(&changed_since_seen_text(shown), &now);
            journaled(
                live,
                deps,
                &refused_heading,
                shown,
                LoopbackReply::error(why),
            )
        }
        Written::Refused(why) => refused(
            live,
            deps,
            &refused_heading,
            format!("refused: {shown}: {why}"),
        ),
    }
}

/// A medium's call refused: journaled under `heading` with why, and answered as an error.
fn refused(live: &LiveTask, deps: &TaskDeps, heading: &str, why: String) -> LoopbackReply {
    journaled(live, deps, heading, &why, LoopbackReply::error(why.clone()))
}

/// A refusal with the file's text now after it, so the agent sees what is there (it does not
/// count as reading the file: claude can cut a long tool result).
fn with_the_text_now(why: &str, now: &str) -> String {
    format!("{why} Its text now:\n{now}")
}

/// Why a write over a file that changed since the agent last read or wrote it is refused.
///
/// Example: `refused: src/cancel.py changed since you last read or wrote it (the person's edits
/// win). …`.
fn changed_since_seen_text(shown: &str) -> String {
    format!(
        "refused: {shown} changed since you last read or wrote it (the person's edits win). Read it whole again with Read and write again, or change it with edit_file."
    )
}

/// Why a `write_file` over a file the agent has not read whole is refused.
///
/// Example: `refused: src/workout.rs: write_file replaces the whole file, and in this run you
/// have not read all of it with Read. …`.
fn not_seen_whole_text(shown: &str) -> String {
    format!(
        "refused: {shown}: write_file replaces the whole file, and in this run you have not read all of it with Read. Read it whole with Read and write again, or change it with edit_file. A file too long to Read whole, or one the person's editor holds with unsaved edits (Read shows the disk), is changed with edit_file."
    )
}

/// Why a medium does not touch a file that is not UTF-8 text.
///
/// Example: `refused: assets/logo.bin: lackey changes only UTF-8 text files, and this one cannot
/// be read as one (stream did not contain valid UTF-8); leave it as it is.`
fn unreadable_text(shown: &str, why: &str) -> String {
    format!(
        "refused: {shown}: lackey changes only UTF-8 text files, and this one cannot be read as one ({why}); leave it as it is."
    )
}

/// The answer to a landed write: where it landed, and spellbook's line when the file holds a
/// generated region.
///
/// Example: `written: src/cancel.py (in the editor, unsaved)`; from the terminal, `written:
/// src/cancel.py (saved to the disk)`.
fn written_text(shown: &str, text: &str, lands: WritesLand) -> String {
    let landed = match lands {
        WritesLand::InTheEditor => format!("written: {shown} (in the editor, unsaved)"),
        WritesLand::OnTheDisk => format!("written: {shown} (saved to the disk)"),
    };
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
