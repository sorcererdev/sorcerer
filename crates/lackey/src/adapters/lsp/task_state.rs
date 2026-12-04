//! The task's view, sent to an editor that handles `sorcerer/task` and answered to
//! `lackey.taskState`: the running task, else the last finished one that still has marks
//! (`TaskView`, `domain/task_view.rs`). It is sent on every change of the task (what it does,
//! a journal entry, a write, a save), at most four times a second, and once more, at once,
//! when the task ends.

use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sorcerer_lsp::uri_of;

use crate::domain::log_text::title_of;
use crate::domain::placement::ReplyPlace;
use crate::domain::status::TaskProgress;
use crate::domain::task::{TaskRecord, TaskState};
use crate::domain::task_view::{
    FileView, JournalLine, JournalLines, Place, QuestionView, TaskView, lines_added_and_taken,
    task_view_of,
};
use crate::ports::editor::JournalEntry;

use super::server_state::{Server, lock};
use super::tasks::{ShownFile, ShownTask};

/// The notification an editor lists in `initializationOptions.handles` to be sent the view.
const TASK_METHOD: &str = "sorcerer/task";

/// What the latest task said about itself that its record does not hold.
#[derive(Debug, Clone)]
pub(super) struct ViewedTask {
    id: String,
    progress: TaskProgress,
    journal: JournalLines,
    done_text: Option<String>,
}

impl ViewedTask {
    /// A task the server has heard nothing from yet (one finished before the server started
    /// hearing it): its title, nothing else.
    pub(super) fn of(record: &TaskRecord) -> ViewedTask {
        ViewedTask {
            id: record.id.clone(),
            progress: TaskProgress::of(&title_of(&record.instruction), ""),
            journal: JournalLines::default(),
            done_text: None,
        }
    }
}

/// When the view was last sent, and whether a send waits for its turn.
#[derive(Debug, Default)]
pub(super) struct TaskSends {
    last_sent: Option<Instant>,
    waiting: bool,
}

/// What to do with a change of the task.
#[derive(Debug, PartialEq, Eq)]
enum SendTurn {
    Now,
    /// After this wait, the view as it is then.
    After(Duration),
    /// A send already waits; it will carry this change.
    AlreadyWaiting,
}

impl TaskSends {
    /// Whether a change seen at `now` is sent now, later, or by the send already waiting, when
    /// a view is sent at most once `every` so long.
    ///
    /// Example: every 250 ms and sent at 0 ms, a change at 100 ms is sent after 150 ms, and one
    /// at 120 ms rides with it.
    fn turn(&mut self, now: Instant, every: Duration) -> SendTurn {
        if self.waiting {
            return SendTurn::AlreadyWaiting;
        }
        match self.last_sent.map(|last| now.duration_since(last)) {
            Some(since) if since < every => {
                self.waiting = true;
                SendTurn::After(every - since)
            }
            _ => {
                self.last_sent = Some(now);
                SendTurn::Now
            }
        }
    }

    /// The view was sent at `now`, by whatever path: a send that waited is no longer due.
    fn sent(&mut self, now: Instant) {
        self.last_sent = Some(now);
        self.waiting = false;
    }
}

impl Server {
    /// The view of the task now: the running one, else the last finished one that waits on its
    /// question or has a mark left; `None` when there is neither.
    pub(super) fn task_view(&self) -> Option<TaskView> {
        let running = lock(&self.live_task).as_ref().map(|live| live.id.clone());
        let id = running.or_else(|| {
            lock(&self.shown)
                .iter()
                .rev()
                .find(|task| {
                    task.record.state == TaskState::Waiting
                        || task.files.iter().any(|file| !file.settled)
                })
                .map(|task| task.record.id.clone())
        })?;
        self.view_of(&id)
    }

    /// `lackey.taskState`: the view now, or `null`.
    pub(super) fn task_state(&self) -> Value {
        self.task_view().map_or(Value::Null, |view| json!(view))
    }

    /// What the running task does now, kept for its view, which is sent.
    pub(super) fn task_progressed(self: &Arc<Self>, task: &str, progress: &TaskProgress) {
        self.change_viewed(task, |viewed| ViewedTask {
            progress: progress.clone(),
            ..viewed
        });
        self.task_changed(task);
    }

    /// An entry of the running task's journal, stamped with the seconds since it started, kept
    /// for its view, which is sent.
    pub(super) fn task_journaled(self: &Arc<Self>, task: &str, entry: &JournalEntry) {
        let started = lock(&self.live_task)
            .as_ref()
            .filter(|live| live.id == task)
            .map(|live| live.record().started);
        let Some(started) = started else { return };
        let line = JournalLine {
            seconds: seconds_since(started, self.cfg.clock.now()),
            kind: entry.heading.clone(),
            text: entry.text.clone(),
        };
        self.change_viewed(task, |viewed| ViewedTask {
            journal: viewed.journal.push(line),
            ..viewed
        });
        self.task_changed(task);
    }

    /// The task changed: its view is sent now, or once a quarter of a second has passed since
    /// the last one, to an editor that handles `sorcerer/task`.
    pub(super) fn task_changed(self: &Arc<Self>, task: &str) {
        if !self.client.handles(TASK_METHOD) {
            return;
        }
        // held while the view is sent, so two sends never cross: a waiting send can never land
        // after the one that says the task ended
        let mut sends = lock(&self.task_sends);
        match sends.turn(Instant::now(), self.cfg.task_view_every) {
            SendTurn::Now => self.send_view_of(task),
            SendTurn::After(wait) => {
                let server = Arc::clone(self);
                let task = task.to_string();
                std::thread::spawn(move || {
                    std::thread::sleep(wait);
                    server.send_waiting_view(&task);
                });
            }
            SendTurn::AlreadyWaiting => {}
        }
    }

    /// What the task said about itself, with the done message that ended its run, for the
    /// finished task to keep: a view sent later (its save, its being kept) still has them when
    /// another task has run since.
    pub(super) fn viewed_at_end(&self, task: &TaskRecord, done_text: &str) -> ViewedTask {
        ViewedTask {
            done_text: Some(done_text.to_string()),
            ..self.viewed_of(task)
        }
    }

    /// The task ended and is now among the shown tasks: its view says so, sent at once
    /// (`standing: ended`). A send still waiting is dropped.
    pub(super) fn task_view_ends(&self, task: &TaskRecord) {
        if !self.client.handles(TASK_METHOD) {
            return;
        }
        let mut sends = lock(&self.task_sends);
        sends.sent(Instant::now());
        self.send_view_of(&task.id);
    }

    /// The view of a finished task that is no longer marked (kept, undone, or still waiting on
    /// its question with its files settled), sent once more so the editor sees where it stands.
    pub(super) fn task_view_settled(&self, shown: &ShownTask) {
        if !self.client.handles(TASK_METHOD) {
            return;
        }
        let mut sends = lock(&self.task_sends);
        sends.sent(Instant::now());
        self.client.notify_sorcerer(
            TASK_METHOD,
            json!(self.view_from(
                &shown.record,
                shown.record.started,
                &shown.files,
                &shown.viewed
            )),
        );
    }

    fn send_waiting_view(&self, task: &str) {
        let mut sends = lock(&self.task_sends);
        if !sends.waiting {
            return;
        }
        sends.sent(Instant::now());
        self.send_view_of(task);
    }

    fn send_view_of(&self, task: &str) {
        if let Some(view) = self.view_of(task) {
            self.client.notify_sorcerer(TASK_METHOD, json!(view));
        }
    }

    /// The view of the task `id`, running or finished and still listed.
    fn view_of(&self, id: &str) -> Option<TaskView> {
        let live = lock(&self.live_task).clone().filter(|live| live.id == id);
        if let Some(live) = live {
            let record = live.record();
            let viewed = self.viewed_of(&record);
            return Some(self.view_from(
                &record,
                live.run_started,
                &self.files_of_task(id),
                &viewed,
            ));
        }
        let shown = lock(&self.shown)
            .iter()
            .find(|task| task.record.id == id)
            .cloned()?;
        Some(self.view_from(
            &shown.record,
            shown.record.started,
            &shown.files,
            &shown.viewed,
        ))
    }

    /// What the running task last said about itself; for a task the server has heard nothing
    /// from, its title.
    fn viewed_of(&self, record: &TaskRecord) -> ViewedTask {
        lock(&self.viewed)
            .clone()
            .filter(|viewed| viewed.id == record.id)
            .unwrap_or_else(|| ViewedTask::of(record))
    }

    /// The view of a task from its record, when its run started, its files and what it said
    /// about itself.
    fn view_from(
        &self,
        record: &TaskRecord,
        run_started: DateTime<Utc>,
        files: &[ShownFile],
        viewed: &ViewedTask,
    ) -> TaskView {
        let home = self.home_of(record);
        let question = self
            .question_of(&record.id)
            .or_else(|| QuestionView::parked(record, &home));
        let view = task_view_of(record, &viewed.progress, run_started, home)
            .with_files(files.iter().map(file_view_of).collect())
            .with_journal(&viewed.journal)
            .asking(question);
        match &viewed.done_text {
            Some(done_text) if !record.state.agent_runs() => view.ended_with(done_text),
            _ => view,
        }
    }

    /// The instruction's line: where the task's mark is now while it runs (it moves with the
    /// lines added above it), else where it was asked.
    fn home_of(&self, record: &TaskRecord) -> Place {
        let line = self.work_line(&record.id).unwrap_or(record.line);
        Place {
            uri: uri_text(&self.root.join(&record.file)),
            line: line.saturating_sub(1),
        }
    }

    /// The question the task waits on, if any: its text and where it is (its first line).
    fn question_of(&self, task: &str) -> Option<QuestionView> {
        let pending = self
            .open_questions()
            .into_iter()
            .find(|pending| pending.task.id == task)?;
        let path = self.question_file(&pending);
        let line = self
            .question_lines(&pending, &self.text_now(&path))
            .map_or(pending.task.line, |lines| lines.start);
        Some(QuestionView {
            text: pending.question.text.clone(),
            uri: uri_text(&path),
            line: line.saturating_sub(1),
            in_note: matches!(pending.question.placed, ReplyPlace::Note { .. }),
        })
    }

    /// The latest task's own part of the view, changed; a task other than the one kept starts
    /// afresh.
    fn change_viewed(&self, task: &str, change: impl FnOnce(ViewedTask) -> ViewedTask) {
        let mut viewed = lock(&self.viewed);
        let now = viewed
            .take()
            .filter(|viewed| viewed.id == task)
            .unwrap_or_else(|| ViewedTask {
                id: task.to_string(),
                progress: TaskProgress::of("", ""),
                journal: JournalLines::default(),
                done_text: None,
            });
        *viewed = Some(change(now));
    }
}

fn file_view_of(file: &ShownFile) -> FileView {
    let (added, taken) = lines_added_and_taken(file.before.as_deref(), &file.after);
    FileView {
        uri: uri_text(&file.editor_path),
        relative: file.relative.clone(),
        line: file.first_changed_line.saturating_sub(1),
        added,
        taken,
        saved: file.saved,
        new: file.new,
    }
}

fn uri_text(path: &std::path::Path) -> String {
    uri_of(path).as_str().to_string()
}

fn seconds_since(start: DateTime<Utc>, now: DateTime<Utc>) -> u64 {
    (now - start).num_seconds().max(0) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_within_a_quarter_second_of_a_send_waits_its_turn_and_the_next_rides_with_it() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let every = Duration::from_millis(250);
        let mut sends = TaskSends::default();
        assert_eq!(sends.turn(at(0), every), SendTurn::Now);
        assert_eq!(
            sends.turn(at(100), every),
            SendTurn::After(Duration::from_millis(150))
        );
        assert_eq!(sends.turn(at(120), every), SendTurn::AlreadyWaiting);
        sends.sent(at(250));
        assert_eq!(
            sends.turn(at(300), every),
            SendTurn::After(Duration::from_millis(200))
        );
        sends.sent(at(500));
        assert_eq!(sends.turn(at(800), every), SendTurn::Now);
    }
}
