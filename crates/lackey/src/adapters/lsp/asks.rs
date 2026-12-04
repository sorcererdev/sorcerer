//! Lackey's questions in the editor, as text (design 2.2–2.4):
//!
//! - a question of the agent's, placed by Jev under the instruction or in the task's note
//!   (`PendingAsk`): its mark on its lines, its options as actions, the answer typed under it
//!   (`answer_lines_under`) sent only by *send this answer* (R14), *Go to lackey's question*
//!   from any line, and *Dismiss*. An answer within the wait is the agent's `ask` result; one
//!   that comes after resumes the waiting task (R3);
//! - a command's permission question, picked from a list, or as choices on the instruction's
//!   line in an editor with no picker (`PendingChoice`).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use crossbeam_channel::Sender;
use lsp_types::{MessageType, Position, Range};
use sorcerer_core::domain::language::CommentMarks;
use sorcerer_core::domain::unit::Span;
use sorcerer_lsp::Answer;

use crate::adapters::jsonl_task_store::JsonlTaskStore;
use crate::adapters::state_files::StateFiles;
use crate::domain::log_text::title_of;
use crate::domain::placement::{
    Placement, QuestionOptions, ReplyKind, ReplyPlace, question_reply_text,
};
use crate::domain::task::{OpenQuestion, TaskRecord, TaskState};
use crate::ports::editor::{Asked, PermissionAsk, TaskReply};
use crate::ports::task_store::TaskStore;
use crate::usecases::end_task::record_task_end;
use crate::usecases::place_reply::write_as;

use super::placed::{Landed, instruction_lines, task_origin};
use super::server_state::{Server, lock};

/// The heading a question has in the task's note; the answer runs to the next one.
pub(super) const NOTE_QUESTION_HEADING: &str = "## lackey asks";

/// A question of the agent's, up in the editor.
#[derive(Clone)]
pub(super) struct PendingAsk {
    /// The task as it stood when it asked: its file, instruction and id.
    pub task: TaskRecord,
    pub question: OpenQuestion,
    /// Where the agent's wait stands.
    pub waiting: AgentWaits,
}

/// Whether the agent is waiting on a question's answer right now.
#[derive(Clone)]
pub(super) enum AgentWaits {
    /// Within the live wait: the answer goes to the agent's `ask` call.
    Live(Sender<Asked>),
    /// The wait is over (the task carries on, or is parked): an answer resumes the task.
    NoLonger,
    /// Answered: kept until the task ends, so its lines can be taken out of a code file (R10).
    Answered,
}

/// A command's permission question waiting on a line (an editor with no picker).
#[derive(Clone)]
pub(super) struct PendingChoice {
    pub id: String,
    pub editor_path: PathBuf,
    /// From 1.
    pub line: u32,
    pub question: String,
    pub options: Vec<String>,
    pub answer: Sender<String>,
}

/// The answer typed under a question: its lines (from 1) and its text, comment marks taken off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TypedAnswer {
    pub lines: Span,
    pub text: String,
}

/// How the answer under a question is read: in a code or prose file, or in a note.
#[derive(Debug, Clone, Copy)]
pub(super) enum AnswerForm<'a> {
    /// Under a question written into a file: with the file's comment marks, or none in prose.
    Inline(Option<&'a CommentMarks>),
    InNote,
}

impl Server {
    /// The agent's question (placed already) put to the person and waited on, up to `wait`:
    ///
    /// 1. kept with where it is, its marks drawn, the task's view told;
    /// 2. the message `lackey asks (title): … · <key> to answer`;
    /// 3. the wait: an answer or a dismissal ends it; with none, the question stays up, the
    ///    agent no longer waits on it, and an answer that comes later resumes the task.
    pub(super) fn ask_question(
        self: &Arc<Self>,
        task: &TaskRecord,
        question: &OpenQuestion,
        wait: Duration,
    ) -> Asked {
        let (sender, answer) = crossbeam_channel::bounded(1);
        let pending = PendingAsk {
            task: task.clone(),
            question: question.clone(),
            waiting: AgentWaits::Live(sender),
        };
        lock(&self.questions).push(pending.clone());
        self.question_shown(&pending);
        self.client
            .say(MessageType::INFO, &self.asks_text(task, question));
        let asked = answer.recv_timeout(wait).unwrap_or(Asked::NotYet);
        self.agent_stopped_waiting(&question.id, &asked);
        asked
    }

    /// After the agent's wait: an answered question is kept for its lines' sake, a dismissed
    /// one goes, an unanswered one stays up for a later answer.
    fn agent_stopped_waiting(self: &Arc<Self>, id: &str, asked: &Asked) {
        let pending = {
            let mut questions = lock(&self.questions);
            let Some(at) = questions.iter().position(|known| known.question.id == id) else {
                return;
            };
            questions[at].waiting = match asked {
                Asked::Answered(_) => AgentWaits::Answered,
                Asked::NotYet | Asked::Dismissed => AgentWaits::NoLonger,
            };
            let pending = questions[at].clone();
            if *asked == Asked::Dismissed {
                questions.remove(at);
            }
            pending
        };
        if *asked == Asked::Dismissed {
            self.take_out_question(&pending);
        }
        self.question_shown(&pending);
    }

    /// Its marks drawn again, and the task's view told.
    fn question_shown(self: &Arc<Self>, pending: &PendingAsk) {
        self.publish(&self.question_file(pending));
        if pending.question.placed != ReplyPlace::WaitsOnItsMark {
            self.publish(&self.root.join(&pending.task.file));
        }
        self.task_changed(&pending.task.id);
    }

    /// `lackey asks (rename Order to Purchase): Rename the table too? · <leader>mlr to
    /// answer`.
    fn asks_text(&self, task: &TaskRecord, question: &OpenQuestion) -> String {
        format!(
            "lackey asks ({}): {} · {} to answer",
            title_of(&task.instruction),
            Question::of(&question.text).first_line_marked(),
            self.go_to_key()
        )
    }

    /// The key that runs *Go to lackey's question*, or the action's name.
    pub(super) fn go_to_key(&self) -> String {
        self.client
            .key_for("goToQuestion")
            .unwrap_or_else(|| "lackey: Go to lackey's question".into())
    }

    /// The questions that wait: every question not yet answered, live or parked.
    pub(super) fn open_questions(&self) -> Vec<PendingAsk> {
        lock(&self.questions)
            .iter()
            .filter(|pending| !matches!(pending.waiting, AgentWaits::Answered))
            .cloned()
            .collect()
    }

    /// The file a question's text is in: the task's note, else the instruction's file.
    pub(super) fn question_file(&self, pending: &PendingAsk) -> PathBuf {
        match &pending.question.placed {
            ReplyPlace::Note { path } => self.root.join(path),
            _ => self.root.join(&pending.task.file),
        }
    }

    /// Where a question is now, in its file's text: its lines (from 1). An inline or noted
    /// question is found by its text, nearest the instruction; one that waits on its mark is
    /// on the instruction's first line. `None` when its text is gone.
    pub(super) fn question_lines(&self, pending: &PendingAsk, text: &str) -> Option<Span> {
        let instruction = instruction_lines(text, &pending.task);
        match &pending.question.placed {
            ReplyPlace::Inline { written } => {
                let near = instruction.map_or(pending.task.line, |lines| lines.end);
                block_span(text, written, near)
            }
            ReplyPlace::Note { .. } => {
                block_span(text, &note_question_block(&pending.question.text), 1)
            }
            ReplyPlace::WaitsOnItsMark => {
                let line = instruction.map_or(pending.task.line, |lines| lines.start);
                Some(Span {
                    start: line,
                    end: line,
                })
            }
        }
    }

    /// The answer the person typed under a question, as it stands; `None` when the question
    /// waits on its mark, or its text is gone.
    pub(super) fn typed_answer(&self, pending: &PendingAsk) -> Option<TypedAnswer> {
        if pending.question.placed == ReplyPlace::WaitsOnItsMark {
            return None;
        }
        let text = self.text_now(&self.question_file(pending));
        let lines = self.question_lines(pending, &text)?;
        let marks = self.question_marks_of(pending);
        let form = match &pending.question.placed {
            ReplyPlace::Note { .. } => AnswerForm::InNote,
            _ => AnswerForm::Inline(marks.as_ref()),
        };
        answer_lines_under(&text, lines, form)
    }

    /// The comment marks the question was written with: the file's, or none in prose.
    fn question_marks_of(&self, pending: &PendingAsk) -> Option<CommentMarks> {
        let project = self.project()?;
        self.task_marks_of(&project, &pending.task)
    }

    /// *send this answer*: what is typed under the question, sent; with nothing typed, the
    /// person is told where to type.
    pub(super) fn send_typed_answer(self: &Arc<Self>, id: &str) {
        let Some(pending) = self.open_question(id) else {
            return;
        };
        match self.typed_answer(&pending) {
            Some(typed) if !typed.text.is_empty() => self.answer_question(id, &typed.text),
            _ => self.client.say(
                MessageType::INFO,
                "lackey: type your answer under the question first, then send it",
            ),
        }
    }

    /// An answer to a question (an option picked, or the typed text): the agent's result while
    /// it waits; else the waiting task resumed with it (R3). Saving never comes here (R14).
    pub(super) fn answer_question(self: &Arc<Self>, id: &str, answer: &str) {
        let Some(pending) = self.open_question(id) else {
            return;
        };
        match &pending.waiting {
            AgentWaits::Live(sender) => {
                let _ = sender.send(Asked::Answered(answer.to_string()));
            }
            _ => self.resume_with_answer(&pending, answer),
        }
    }

    fn open_question(&self, id: &str) -> Option<PendingAsk> {
        self.open_questions()
            .into_iter()
            .find(|pending| pending.question.id == id)
    }

    /// The parked task resumed with the answer. Refused (busy, the cap spent), the question
    /// stays up and its text is left alone.
    fn resume_with_answer(self: &Arc<Self>, pending: &PendingAsk, answer: &str) {
        if self.resume_task(&pending.task.id, answer) {
            self.question_answered(&pending.question.id);
            self.client
                .say(MessageType::INFO, "lackey: answer sent · resuming…");
        }
    }

    /// The question is answered: kept for its lines until the task ends.
    fn question_answered(self: &Arc<Self>, id: &str) {
        let pending = {
            let mut questions = lock(&self.questions);
            let Some(pending) = questions.iter_mut().find(|known| known.question.id == id) else {
                return;
            };
            pending.waiting = AgentWaits::Answered;
            pending.clone()
        };
        self.question_shown(&pending);
    }

    /// *Dismiss* on a question: closed. A live wait ends with it (the agent is told); a parked
    /// task ends `done` with what it did. Its lines leave a code file (R10).
    pub(super) fn dismiss_question(self: &Arc<Self>, id: &str) {
        let Some(pending) = self.open_question(id) else {
            return;
        };
        if let AgentWaits::Live(sender) = &pending.waiting {
            let _ = sender.send(Asked::Dismissed);
            return;
        }
        lock(&self.questions).retain(|known| known.question.id != id);
        let ended = self.waiting_task_ended_done(&pending.task.id);
        self.take_out_question(&pending);
        self.question_shown(&pending);
        if let Some(ended) = ended {
            self.task_settled_done(&ended);
        }
    }

    /// A waiting task recorded `done`, its question closed; `None` when it is not waiting.
    fn waiting_task_ended_done(&self, id: &str) -> Option<TaskRecord> {
        let project = self.project()?;
        let store = JsonlTaskStore::at(StateFiles::for_project(&project).ok()?.tasks());
        let task = store
            .read()
            .ok()?
            .tasks
            .into_iter()
            .find(|task| task.id == id && task.state == TaskState::Waiting)?;
        let closed = TaskRecord {
            question: None,
            ..task
        };
        Some(record_task_end(
            &closed,
            TaskState::Done,
            &store,
            self.cfg.clock.as_ref(),
        ))
    }

    /// The task's questions taken out of code files once it ends `done` (R10): each inline
    /// question and the answer typed under it, when still there as written. Notes and prose
    /// keep theirs; the journal keeps both.
    pub(super) fn take_out_questions_of(&self, task: &TaskRecord) {
        let of_the_task: Vec<PendingAsk> = {
            let mut questions = lock(&self.questions);
            let (taken, kept): (Vec<PendingAsk>, Vec<PendingAsk>) = questions
                .drain(..)
                .partition(|pending| pending.task.id == task.id);
            *questions = kept;
            taken
        };
        for pending in &of_the_task {
            self.take_out_question(pending);
        }
    }

    /// An inline question in a code file, and the answer under it, taken out of the open
    /// buffer as one edit; the task's own text of that file follows, so its undo still holds.
    fn take_out_question(&self, pending: &PendingAsk) {
        let ReplyPlace::Inline { .. } = &pending.question.placed else {
            return;
        };
        let Some(project) = self.project() else {
            return;
        };
        if self.task_marks_of(&project, &pending.task).is_none() {
            return; // prose keeps its question and answer
        }
        let path = self.root.join(&pending.task.file);
        let Some((version, text)) = self.client.text_of(&path) else {
            return;
        };
        let Some(question) = self.question_lines(pending, &text) else {
            return;
        };
        let last = self
            .typed_answer(pending)
            .map_or(question.end, |typed| typed.lines.end);
        let after = text_without_lines(&text, question.start, last);
        let landed = self.land_text(&project, &pending.task.file, (version, &text), &after);
        if landed == Landed::Applied {
            self.looked_at_own_edit(&path, &after);
            self.task_file_now(&pending.task.id, &path, &after);
        }
    }

    /// *Go to lackey's question*: the cursor on the line under the question where the answer
    /// goes (an empty answer line is put in when there is none), the file shown and focused.
    pub(super) fn go_to_question(&self) {
        let Some(pending) = self.open_questions().into_iter().next() else {
            return self
                .client
                .say(MessageType::INFO, "lackey: no question waits for you");
        };
        let path = self.question_file(&pending);
        let selection = self
            .answer_line_ready(&pending, &path)
            .map(|(line, column)| Range {
                start: Position::new(line - 1, column),
                end: Position::new(line - 1, column),
            });
        self.client.show_document(&path, selection);
    }

    /// The line (from 1) and column where the answer is typed: the end of what is typed
    /// already, else a new empty answer line under the question.
    fn answer_line_ready(&self, pending: &PendingAsk, path: &Path) -> Option<(u32, u32)> {
        let text = self.text_now(path);
        if let Some(typed) = self
            .typed_answer(pending)
            .filter(|typed| !typed.text.is_empty())
        {
            let last = text.lines().nth(typed.lines.end as usize - 1).unwrap_or("");
            return Some((typed.lines.end, utf16_len(last)));
        }
        let question = self.question_lines(pending, &text)?;
        if pending.question.placed == ReplyPlace::WaitsOnItsMark {
            return Some((question.start, 0));
        }
        let empty_line = match &pending.question.placed {
            ReplyPlace::Note { .. } => "\n".to_string(),
            _ => empty_answer_line(&text, question, self.question_marks_of(pending).as_ref()),
        };
        let typed_at = (
            question.end + 1,
            utf16_len(empty_line.trim_end_matches('\n')),
        );
        let Some((version, open)) = self.client.text_of(path) else {
            return Some(typed_at);
        };
        let after = text_with_line_after(&open, question.end, &empty_line);
        let (project, file) = (self.project()?, self.relative(path)?);
        if self.land_text(&project, &file, (version, &open), &after) == Landed::Applied {
            self.looked_at_own_edit(path, &after);
        }
        Some(typed_at)
    }

    /// *Put inline* or *Move to a note* on a question: taken from where it is and written where
    /// the person says, and kept with its new place (on the task's record too, when parked).
    pub(super) fn overrule_question(self: &Arc<Self>, id: &str, to: Placement) {
        let Some(pending) = self.open_question(id) else {
            return;
        };
        let there_already = matches!(
            (&pending.question.placed, to),
            (ReplyPlace::Inline { .. }, Placement::Inline)
                | (ReplyPlace::Note { .. }, Placement::NewBuffer)
        );
        let Some(project) = self.project().filter(|_| !there_already) else {
            return;
        };
        self.take_out_question(&pending);
        let options = QuestionOptions {
            options: pending.question.options.clone(),
            default: pending.question.default.clone(),
        };
        let text = question_reply_text(&pending.question.text);
        let title = title_of(&pending.task.instruction);
        let reply = TaskReply {
            task: &pending.task,
            title: &title,
            text: &text,
            kind: ReplyKind::Question,
            options: Some(&options),
        };
        let Some(deps) = self.task_place_deps(&project, &reply) else {
            return;
        };
        let place = write_as(to, &text, &task_origin(&pending.task), &deps);
        let moved = PendingAsk {
            question: OpenQuestion {
                placed: place,
                ..pending.question.clone()
            },
            ..pending.clone()
        };
        if let Some(known) = lock(&self.questions)
            .iter_mut()
            .find(|known| known.question.id == id)
        {
            known.question = moved.question.clone();
        }
        self.parked_question_moved(&moved);
        self.question_shown(&pending);
        self.question_shown(&moved);
    }

    /// A parked task's record follows its question's new place, so a restart finds it there.
    fn parked_question_moved(&self, moved: &PendingAsk) {
        let Some(project) = self.project() else {
            return;
        };
        let Ok(state) = StateFiles::for_project(&project) else {
            return;
        };
        let store = JsonlTaskStore::at(state.tasks());
        let parked = store.read().ok().and_then(|rows| {
            rows.tasks.into_iter().find(|task| {
                task.state == TaskState::Waiting
                    && task.question.as_ref().map(|question| &question.id)
                        == Some(&moved.question.id)
            })
        });
        if let Some(parked) = parked {
            let _ = store.append(&TaskRecord {
                question: Some(moved.question.clone()),
                ..parked
            });
        }
    }

    /// At the server's start: every task found waiting has its question up again (its marks,
    /// its actions), so an answer resumes it.
    pub(super) fn questions_left_waiting(&self, tasks: &[TaskRecord]) {
        let waiting = tasks
            .iter()
            .filter(|task| task.state == TaskState::Waiting)
            .filter_map(|task| {
                Some(PendingAsk {
                    task: task.clone(),
                    question: task.question.clone()?,
                    waiting: AgentWaits::NoLonger,
                })
            });
        lock(&self.questions).extend(waiting);
    }

    /// The agent's text for a file, with the task's open inline questions kept in it: the
    /// agent's text never holds lackey's own lines (it read the file before they went in), and
    /// without this its write would take the question from under the person.
    pub(super) fn with_questions_kept(
        &self,
        task: &str,
        file: &Path,
        before: &str,
        text: &str,
    ) -> String {
        let path = self.root.join(file);
        self.open_questions()
            .into_iter()
            .filter(|pending| pending.task.id == task && self.root.join(&pending.task.file) == path)
            .fold(text.to_string(), |text, pending| {
                let ReplyPlace::Inline { written } = &pending.question.placed else {
                    return text;
                };
                let was_there = self.question_lines(&pending, before).is_some();
                let is_there = self.question_lines(&pending, &text).is_some();
                match instruction_lines(&text, &pending.task) {
                    Some(instruction) if was_there && !is_there => {
                        text_with_line_after(&text, instruction.end, written)
                    }
                    _ => text,
                }
            })
    }
}

impl Server {
    /// Asks a command's permission: the picker (`window/showMessageRequest`) where the editor
    /// has one, else choices on the instruction's line (code actions); waits at most `wait`.
    pub(super) fn ask_permission(
        &self,
        task: &str,
        ask: &PermissionAsk,
        wait: Duration,
    ) -> Option<String> {
        match self.ask_in_the_picker(ask, wait) {
            Some(Answer::Picked(picked)) => Some(picked),
            Some(Answer::Unsupported) => self.ask_on_the_line(task, ask, wait),
            _ => None,
        }
    }

    /// A question of more than one line (a command with a heredoc, a script) is said whole
    /// first, as a message, and the picker shows its first line: a picker's prompt is one line.
    fn ask_in_the_picker(&self, ask: &PermissionAsk, wait: Duration) -> Option<Answer> {
        let (sender, answer) = crossbeam_channel::bounded(1);
        let options: Vec<&str> = ask.options.iter().map(String::as_str).collect();
        let question = Question::of(&ask.question);
        if question.rest.is_some() {
            self.client
                .say(MessageType::INFO, &format!("lackey asks: {}", ask.question));
        }
        self.client
            .ask(&question.picker_text(), &options, move |picked| {
                let _ = sender.send(picked);
            });
        answer.recv_timeout(wait).ok()
    }

    fn ask_on_the_line(&self, task: &str, ask: &PermissionAsk, wait: Duration) -> Option<String> {
        let (sender, answer) = crossbeam_channel::bounded(1);
        let pending = PendingChoice {
            id: format!(
                "{task}-{}",
                self.asks_put.fetch_add(1, Ordering::SeqCst) + 1
            ),
            editor_path: self.root.join(&ask.file),
            line: ask.line,
            question: ask.question.clone(),
            options: ask.options.clone(),
            answer: sender,
        };
        let (id, path) = (pending.id.clone(), pending.editor_path.clone());
        lock(&self.asks).push(pending);
        self.publish(&path);
        self.client.say(
            MessageType::INFO,
            &format!(
                "lackey asks: {} (choices on {}:{})",
                Question::of(&ask.question).first_line_marked(),
                ask.file,
                ask.line
            ),
        );
        let answered = answer.recv_timeout(wait);
        lock(&self.asks).retain(|pending| pending.id != id);
        self.publish(&path);
        answered.ok()
    }

    /// The person picked an option of a permission question on a line.
    pub(super) fn answered(&self, id: &str, option: &str) {
        let pending = lock(&self.asks)
            .iter()
            .find(|pending| pending.id == id)
            .cloned();
        if let Some(pending) = pending {
            let _ = pending.answer.send(option.to_string());
        }
    }
}

/// A question as the task's note holds it: its heading, a blank line, the question.
pub(super) fn note_question_block(question: &str) -> String {
    format!("{NOTE_QUESTION_HEADING}\n\n{}\n", question.trim())
}

/// Where a block of whole lines is in a file's text: the lines (from 1) of its occurrence
/// nearest the line `near`; `None` when it is not there as written.
///
/// Example: `# a?\n` in `x\n# a?\ny\n` is line 2 to 2.
pub(super) fn block_span(text: &str, block: &str, near: u32) -> Option<Span> {
    let lines_in_block = block.split_inclusive('\n').count() as u32;
    if lines_in_block == 0 {
        return None;
    }
    text.match_indices(block)
        .filter(|(at, _)| *at == 0 || text[..*at].ends_with('\n'))
        .map(|(at, _)| text[..at].matches('\n').count() as u32 + 1)
        .min_by_key(|start| (i64::from(*start) - i64::from(near)).abs())
        .map(|start| Span {
            start,
            end: start + lines_in_block - 1,
        })
}

/// The answer typed under a question whose text ends at line `question.end` (from 1), by the
/// rule of position (design 2.2), never a model's guess:
///
/// - inline in code: the comment lines directly under the question, up to the first blank or
///   code line, comment marks taken off;
/// - inline in prose: the lines directly under it, up to the first blank line;
/// - in a note: everything after the question, up to the next `## lackey asks` or the end.
///
/// `None` when nothing is under it.
///
/// Example: under `# lackey asks: Rename the table?`, the lines `# keep it,` and `#   add a
/// TODO` answer `keep it,\nadd a TODO`.
pub(super) fn answer_lines_under(
    text: &str,
    question: Span,
    form: AnswerForm,
) -> Option<TypedAnswer> {
    let lines: Vec<&str> = text.lines().collect();
    let under = &lines[(question.end as usize).min(lines.len())..];
    let taken: Vec<&str> = match form {
        AnswerForm::InNote => under
            .iter()
            .take_while(|line| line.trim() != NOTE_QUESTION_HEADING)
            .copied()
            .collect(),
        AnswerForm::Inline(marks) => under
            .iter()
            .take_while(|line| is_answer_line(line, marks))
            .copied()
            .collect(),
    };
    if taken.is_empty() {
        return None;
    }
    let said: Vec<&str> = taken
        .iter()
        .map(|line| without_comment_marks(line, form))
        .collect();
    Some(TypedAnswer {
        lines: Span {
            start: question.end + 1,
            end: question.end + taken.len() as u32,
        },
        text: said.join("\n").trim().to_string(),
    })
}

/// Whether a line under an inline question is part of the answer: not blank, and in code a
/// comment (behind a line comment's mark; any line where comments close).
fn is_answer_line(line: &str, marks: Option<&CommentMarks>) -> bool {
    let line = line.trim();
    match marks {
        _ if line.is_empty() => false,
        Some(marks) if marks.end.is_none() => line.starts_with(marks.start.as_str()),
        _ => true,
    }
}

/// A line of the answer with its comment marks taken off and its spaces trimmed.
fn without_comment_marks<'a>(line: &'a str, form: AnswerForm) -> &'a str {
    let line = line.trim();
    let AnswerForm::Inline(Some(marks)) = form else {
        return line;
    };
    let line = line.strip_prefix(marks.start.as_str()).unwrap_or(line);
    let line = match &marks.end {
        Some(end) => line.strip_suffix(end.as_str()).unwrap_or(line),
        None => line,
    };
    line.trim()
}

/// An empty answer line for under an inline question: at the question's indentation, behind
/// the comment mark (`    # `) in code; empty in prose and where comments close.
fn empty_answer_line(text: &str, question: Span, marks: Option<&CommentMarks>) -> String {
    let last = text.lines().nth(question.end as usize - 1).unwrap_or("");
    let indent: String = last
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    match marks {
        Some(marks) if marks.end.is_none() => format!("{indent}{} \n", marks.start),
        _ => "\n".to_string(),
    }
}

/// The text with `added` (whole lines, ending in a newline) put in after line `end` (from 1).
fn text_with_line_after(text: &str, end: u32, added: &str) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let at = (end as usize).min(lines.len());
    let mut head = lines[..at].concat();
    if !head.is_empty() && !head.ends_with('\n') {
        head.push('\n');
    }
    format!("{head}{added}{}", lines[at..].concat())
}

/// The text with lines `first` to `last` (from 1) taken out.
fn text_without_lines(text: &str, first: u32, last: u32) -> String {
    text.split_inclusive('\n')
        .enumerate()
        .filter(|(index, _)| {
            let line = *index as u32 + 1;
            line < first || line > last
        })
        .map(|(_, line)| line)
        .collect()
}

fn utf16_len(text: &str) -> u32 {
    text.encode_utf16().count() as u32
}

/// A question cut for the places that show one line: its first line, and the rest, if any.
///
/// Example: `lackey wants to run: cat > notes.txt <<EOF\nline one\nEOF` is the first line
/// `lackey wants to run: cat > notes.txt <<EOF` and two more lines.
pub(super) struct Question<'a> {
    pub first_line: &'a str,
    pub rest: Option<&'a str>,
}

impl<'a> Question<'a> {
    pub fn of(question: &'a str) -> Question<'a> {
        match question.split_once('\n') {
            Some((first_line, rest)) if !rest.trim().is_empty() => Question {
                first_line,
                rest: Some(rest),
            },
            _ => Question {
                first_line: question.trim_end(),
                rest: None,
            },
        }
    }

    /// The first line, ending in `…` when there is more.
    pub fn first_line_marked(&self) -> String {
        match self.rest {
            Some(_) => format!("{} …", self.first_line),
            None => self.first_line.to_string(),
        }
    }

    /// What the picker shows: the first line, and how many more there are and where.
    fn picker_text(&self) -> String {
        match self.rest {
            Some(rest) => format!(
                "{} … (+{} lines: the whole of it is in the message before this)",
                self.first_line,
                rest.lines().count()
            ),
            None => self.first_line.to_string(),
        }
    }

    /// A mark's message: the first line, which an editor shows beside the line, then the
    /// rest, which it shows when the mark is hovered or opened.
    pub fn mark_text(&self) -> String {
        match self.rest {
            Some(rest) => format!("lackey asks: {} …\n{rest}", self.first_line),
            None => format!("lackey asks: {}", self.first_line),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hash() -> CommentMarks {
        CommentMarks::line("#")
    }

    fn inline(marks: &CommentMarks) -> AnswerForm<'_> {
        AnswerForm::Inline(Some(marks))
    }

    #[test]
    fn the_answer_is_the_lines_added_under_the_question_up_to_a_blank_line() {
        let marks = hash();
        let text = "# Rename Order.\n# lackey asks: Rename the table?\n# keep it,\n#   add a TODO\n\nclass Order:\n";
        let typed = answer_lines_under(text, Span { start: 2, end: 2 }, inline(&marks));
        assert_eq!(
            typed,
            Some(TypedAnswer {
                lines: Span { start: 3, end: 4 },
                text: "keep it,\nadd a TODO".into()
            })
        );
        let code_follows = "# lackey asks: Rename?\n# keep it\nclass Order:\n";
        let typed = answer_lines_under(code_follows, Span { start: 1, end: 1 }, inline(&marks));
        assert_eq!(
            typed.unwrap().lines,
            Span { start: 2, end: 2 },
            "code is no answer"
        );
        let nothing = "# lackey asks: Rename?\nclass Order:\n";
        let none = answer_lines_under(nothing, Span { start: 1, end: 1 }, inline(&marks));
        assert_eq!(none, None);
        let prose =
            "Rename it.\n\nlackey asks: Which name?\nPurchase, I think.\nOr Order.\n\nMore.\n";
        let typed = answer_lines_under(prose, Span { start: 2, end: 3 }, AnswerForm::Inline(None));
        assert_eq!(typed.unwrap().text, "Purchase, I think.\nOr Order.");
    }

    #[test]
    fn in_a_note_the_answer_runs_to_the_next_question_or_the_end() {
        let note = "# Rename\n\n## lackey asks\n\nHow to migrate?\n\nIn two steps.\n\nFirst the table.\n## lackey asks\n\nAnd the keys?\n";
        let question = block_span(note, &note_question_block("How to migrate?"), 1).unwrap();
        assert_eq!(question, Span { start: 3, end: 5 });
        let typed = answer_lines_under(note, question, AnswerForm::InNote).unwrap();
        assert_eq!(typed.text, "In two steps.\n\nFirst the table.");
        let last = block_span(note, &note_question_block("And the keys?"), 1).unwrap();
        assert_eq!(answer_lines_under(note, last, AnswerForm::InNote), None);
    }

    #[test]
    fn comment_marks_are_taken_off_the_answer() {
        let closing = CommentMarks {
            start: "<!--".into(),
            end: Some("-->".into()),
        };
        let text = "<!-- lackey asks: Keep it? -->\n<!-- yes, keep it -->\n";
        let typed = answer_lines_under(text, Span { start: 1, end: 1 }, inline(&closing));
        assert_eq!(typed.unwrap().text, "yes, keep it");
        let marks = hash();
        let text = "    # lackey asks: Keep it?\n    #    yes\n";
        let typed = answer_lines_under(text, Span { start: 1, end: 1 }, inline(&marks));
        assert_eq!(typed.unwrap().text, "yes");
    }

    #[test]
    fn a_block_is_found_nearest_the_line_asked_at_and_lines_go_in_and_out() {
        let text = "a\n# q?\nb\n# q?\nc\n";
        assert_eq!(
            block_span(text, "# q?\n", 4),
            Some(Span { start: 4, end: 4 })
        );
        assert_eq!(
            block_span(text, "# q?\n", 1),
            Some(Span { start: 2, end: 2 })
        );
        assert_eq!(block_span(text, "# r?\n", 1), None);
        assert_eq!(block_span("x# q?\n", "# q?\n", 1), None, "only whole lines");
        assert_eq!(text_with_line_after("a\nb\n", 1, "# \n"), "a\n# \nb\n");
        assert_eq!(text_without_lines("a\nb\nc\nd\n", 2, 3), "a\nd\n");
        let marks = hash();
        let question = Span { start: 1, end: 1 };
        let empty = empty_answer_line("    # lackey asks: q?\n", question, Some(&marks));
        assert_eq!(empty, "    # \n");
    }

    #[test]
    fn a_question_of_several_lines_shows_its_first_and_keeps_the_rest_for_the_hover() {
        let question = Question::of("lackey wants to run: cat > n.txt <<EOF\none\nEOF");
        assert_eq!(
            question.first_line,
            "lackey wants to run: cat > n.txt <<EOF"
        );
        assert_eq!(
            question.mark_text(),
            "lackey asks: lackey wants to run: cat > n.txt <<EOF …\none\nEOF"
        );
        assert_eq!(
            question.picker_text(),
            "lackey wants to run: cat > n.txt <<EOF … (+2 lines: the whole of it is in the message before this)"
        );
        let one = Question::of("A clock?\n");
        assert_eq!((one.first_line, one.rest), ("A clock?", None));
        assert_eq!(one.mark_text(), "lackey asks: A clock?");
    }
}
