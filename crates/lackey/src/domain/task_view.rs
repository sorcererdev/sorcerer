//! A task as an editor draws it: the one object the language server sends as `sorcerer/task`
//! and answers to `lackey.taskState`. The server writes every sentence in it; an editor only
//! ticks the clock from `startedAt` and picks the colours. In the JSON's own camelCase:
//!
//! ```json
//! { "task": "t3f9a01c2", "title": "rename Order to Purchase",
//!   "state": "running", "standing": "working",
//!   "text": "5 of 16 · writing invoice.txt (212 lines) · $0.61",
//!   "startedAt": "2026-12-03T22:14:05Z", "earlierSeconds": 0,
//!   "spentUsd": 0.61, "capUsd": 2.0,
//!   "home": { "uri": "file:///p/models/order.txt", "line": 11 },
//!   "steps": [ { "text": "models/order.txt", "state": "done" } ],
//!   "question": null,
//!   "files": [ { "uri": "file:///p/models/order.txt", "relative": "models/order.txt",
//!                "line": 12, "added": 12, "taken": 12, "unsaved": true, "new": false } ],
//!   "journal": [ { "seconds": 242, "kind": "said", "text": "Now the billing package." } ] }
//! ```
//!
//! Lines count from 0, as in `sorcerer/working`.

use chrono::{DateTime, Utc};
use serde::Serialize;
use similar::{ChangeTag, TextDiff};

use crate::domain::plan::Step;
use crate::domain::status::{Standing, TaskProgress, progress_text};
use crate::domain::task::{TaskRecord, TaskState};

/// The task's whole state, as the editor is sent it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskView {
    /// The task's id: `t3f9a01c2`.
    pub task: String,
    /// The instruction's first sentence: `rename Order to Purchase`.
    pub title: String,
    /// Where the task is in its life: `running`, `asking`, `done`, `failed`, `stopped`,
    /// `interrupted`, `undone`, `kept`.
    pub state: TaskState,
    pub standing: TaskStanding,
    /// What the task does now, without its title or clock, while it runs: `5 of 16 · writing
    /// invoice.txt · $0.61`; once it has ended, its done message.
    pub text: String,
    /// When this run of the task started; the editor ticks its clock from it.
    pub started_at: DateTime<Utc>,
    /// The seconds of the task's earlier runs, added to the clock; 0 in its first run.
    pub earlier_seconds: u64,
    /// What the task has spent, every run of it, in dollars.
    pub spent_usd: f64,
    /// What it may spend, in dollars.
    pub cap_usd: f64,
    /// Where it was asked: the instruction's line, which its mark stays on.
    pub home: Place,
    /// The agent's list of steps, in its order; empty when it keeps none.
    pub steps: Vec<Step>,
    /// The question it waits on, if any.
    pub question: Option<QuestionView>,
    /// Every file it wrote, in the order it first wrote them.
    pub files: Vec<FileView>,
    /// The last entries of its journal, oldest first (at most 30; the journal file has all).
    pub journal: Vec<JournalLine>,
}

/// Whether the task is getting on with it, waits for the person, or has ended. An editor draws
/// `waitingForAnswer` in its warning colour and takes the corner line away on `ended`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskStanding {
    Working,
    WaitingForAnswer,
    WaitingForPermission,
    /// Nothing has come from the agent for 30 seconds or more.
    Quiet,
    Ended,
}

/// A line of a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Place {
    pub uri: String,
    /// From 0.
    pub line: u32,
}

/// One file the task wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileView {
    pub uri: String,
    /// Relative to the project's root, with `/`.
    pub relative: String,
    /// Its first changed line, from 0.
    pub line: u32,
    /// Lines added and taken since before the task.
    pub added: usize,
    pub taken: usize,
    /// Whether the editor holds text of the task's that is not saved: set by each write of the
    /// task, cleared by a save of the file.
    pub unsaved: bool,
    /// Whether the task created it.
    pub new: bool,
}

/// The question the task waits on, and where it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionView {
    pub text: String,
    pub uri: String,
    /// From 0.
    pub line: u32,
    /// Whether it is in the task's note rather than in the code.
    pub in_note: bool,
}

/// One entry of the journal, as the editor shows it: when, from the task's start, and what.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JournalLine {
    pub seconds: u64,
    /// `said`, `step done` or `tool`.
    pub kind: String,
    pub text: String,
}

/// How many journal entries the view carries.
const JOURNAL_TAIL: usize = 30;

/// The last 30 entries of a task's journal, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JournalTail {
    lines: Vec<JournalLine>,
}

impl JournalTail {
    /// The tail with one more entry; the oldest goes once there are more than 30.
    ///
    /// Example: a tail of 30 entries `0`…`29` with `30` pushed holds `1`…`30`.
    pub fn push(&self, line: JournalLine) -> JournalTail {
        let kept_from = (self.lines.len() + 1).saturating_sub(JOURNAL_TAIL);
        let lines = self.lines[kept_from..]
            .iter()
            .cloned()
            .chain(std::iter::once(line))
            .collect();
        JournalTail { lines }
    }

    pub fn lines(&self) -> &[JournalLine] {
        &self.lines
    }
}

/// The view of a task from its record (id, state, start, the spend once it has ended), what it
/// last said about itself (title, steps, text, spend while it runs, cap, standing) and where it
/// was asked. Its files, journal and question are added with [`TaskView::with_files`],
/// [`TaskView::with_journal`] and [`TaskView::asking`].
///
/// Example: a running task at 5 of 16 steps that has spent $0.61 of $2.00 is `state: running`,
/// `standing: working`, `text: 5 of 16 · writing invoice.txt · $0.61`, `spentUsd: 0.61`,
/// `capUsd: 2.0`.
pub fn task_view_of(record: &TaskRecord, progress: &TaskProgress, home: Place) -> TaskView {
    let ended = record.state.is_over();
    TaskView {
        task: record.id.clone(),
        title: progress.title.clone(),
        state: record.state,
        standing: standing_of(record, progress),
        text: progress_text(progress),
        started_at: record.started,
        earlier_seconds: progress.earlier_seconds,
        spent_usd: if ended {
            record.cost_usd
        } else {
            progress.spent_usd
        },
        cap_usd: progress.cap_usd,
        home,
        steps: progress.steps.clone(),
        question: None,
        files: Vec::new(),
        journal: Vec::new(),
    }
}

impl TaskView {
    pub fn with_files(self, files: Vec<FileView>) -> TaskView {
        TaskView { files, ..self }
    }

    pub fn with_journal(self, journal: &JournalTail) -> TaskView {
        TaskView {
            journal: journal.lines().to_vec(),
            ..self
        }
    }

    pub fn asking(self, question: Option<QuestionView>) -> TaskView {
        TaskView { question, ..self }
    }

    /// An ended task's text is its done message: `lackey: done · rename Order · 16 files, 14
    /// not saved · $1.71 · 12m40s`.
    pub fn ended_with(self, done_text: &str) -> TaskView {
        TaskView {
            text: done_text.to_string(),
            ..self
        }
    }
}

fn standing_of(record: &TaskRecord, progress: &TaskProgress) -> TaskStanding {
    if record.state.is_over() {
        return TaskStanding::Ended;
    }
    if record.state == TaskState::Asking {
        return TaskStanding::WaitingForAnswer;
    }
    match progress.standing {
        Standing::Working => TaskStanding::Working,
        Standing::WaitingForAnswer => TaskStanding::WaitingForAnswer,
        Standing::WaitingForPermission => TaskStanding::WaitingForPermission,
        Standing::Quiet { .. } => TaskStanding::Quiet,
    }
}

/// The lines added and taken from `before` to `after`; a new file (no text before) has only
/// lines added.
///
/// Example: `a\nb\n` to `a\nc\nd\n` adds 2 lines and takes 1.
pub fn lines_added_and_taken(before: Option<&str>, after: &str) -> (usize, usize) {
    let diff = TextDiff::from_lines(before.unwrap_or(""), after);
    diff.iter_all_changes()
        .fold((0, 0), |(added, taken), change| match change.tag() {
            ChangeTag::Insert => (added + 1, taken),
            ChangeTag::Delete => (added, taken + 1),
            ChangeTag::Equal => (added, taken),
        })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::domain::plan::StepState;

    fn running_record() -> TaskRecord {
        let started = "2026-12-03T22:14:05Z".parse().unwrap();
        TaskRecord::started(
            "t7",
            "Rename Order to Purchase.",
            "models/order.txt",
            12,
            started,
        )
    }

    fn progress_at_five_of_sixteen() -> TaskProgress {
        let step = |i: usize| Step {
            text: format!("m{i}.txt"),
            state: if i < 5 {
                StepState::Done
            } else {
                StepState::Waiting
            },
        };
        TaskProgress {
            steps: (0..16).map(step).collect(),
            spent_usd: 0.61,
            cap_usd: 2.0,
            elapsed_seconds: 252,
            ..TaskProgress::of("rename Order to Purchase", "writing invoice.txt")
        }
    }

    fn home() -> Place {
        Place {
            uri: "file:///p/models/order.txt".into(),
            line: 11,
        }
    }

    #[test]
    fn the_view_names_title_state_spend_and_cap() {
        let view = task_view_of(&running_record(), &progress_at_five_of_sixteen(), home());
        let sent = serde_json::to_value(&view).unwrap();
        assert_eq!(sent["task"], "t7");
        assert_eq!(sent["title"], "rename Order to Purchase");
        assert_eq!(sent["state"], "running");
        assert_eq!(sent["standing"], "working");
        assert_eq!(
            sent["text"], "5 of 16 \u{b7} writing invoice.txt \u{b7} $0.61",
            "the clock is the editor's"
        );
        assert_eq!(sent["startedAt"], "2026-12-03T22:14:05Z");
        assert_eq!(sent["spentUsd"], 0.61);
        assert_eq!(sent["capUsd"], 2.0);
        assert_eq!(
            sent["home"],
            json!({ "uri": "file:///p/models/order.txt", "line": 11 })
        );
        assert_eq!(
            sent["steps"][4],
            json!({ "text": "m4.txt", "state": "done" })
        );
        assert_eq!(sent["steps"][5]["state"], "waiting");
        assert_eq!(sent["question"], json!(null));
        assert_eq!(sent["files"], json!([]));

        // once it has ended: the record's exact spend, and its done message
        let done = TaskRecord {
            state: TaskState::Done,
            cost_usd: 0.71,
            ..running_record()
        };
        let ended = task_view_of(&done, &progress_at_five_of_sixteen(), home())
            .ended_with("lackey: done \u{b7} rename Order to Purchase");
        assert_eq!(ended.standing, TaskStanding::Ended);
        assert_eq!(ended.spent_usd, 0.71);
        assert_eq!(ended.text, "lackey: done \u{b7} rename Order to Purchase");

        // a question asked is waited on, whatever the line said last
        let asking = TaskRecord {
            state: TaskState::Asking,
            ..running_record()
        };
        let view = task_view_of(&asking, &progress_at_five_of_sixteen(), home());
        assert_eq!(
            serde_json::to_value(view.standing).unwrap(),
            "waitingForAnswer"
        );
    }

    #[test]
    fn a_resumed_task_carries_its_earlier_seconds() {
        let resumed = TaskProgress {
            earlier_seconds: 600,
            ..progress_at_five_of_sixteen()
        };
        let view = task_view_of(&running_record(), &resumed, home());
        assert_eq!(serde_json::to_value(&view).unwrap()["earlierSeconds"], 600);
        let first_run = task_view_of(&running_record(), &progress_at_five_of_sixteen(), home());
        assert_eq!(first_run.earlier_seconds, 0);
    }

    #[test]
    fn the_journal_tail_keeps_the_last_thirty() {
        let line = |n: u64| JournalLine {
            seconds: n,
            kind: "said".into(),
            text: format!("sentence {n}"),
        };
        let tail = (0..31).fold(JournalTail::default(), |tail, n| tail.push(line(n)));
        assert_eq!(tail.lines().len(), 30);
        assert_eq!(tail.lines()[0], line(1));
        assert_eq!(tail.lines()[29], line(30));
        let view = task_view_of(&running_record(), &progress_at_five_of_sixteen(), home())
            .with_journal(&tail);
        let sent = serde_json::to_value(&view).unwrap();
        assert_eq!(
            sent["journal"][29],
            json!({ "seconds": 30, "kind": "said", "text": "sentence 30" })
        );
    }

    #[test]
    fn a_files_lines_added_and_taken_are_counted_and_sent_with_its_saved_state() {
        assert_eq!(lines_added_and_taken(Some("a\nb\n"), "a\nc\nd\n"), (2, 1));
        assert_eq!(lines_added_and_taken(None, "a\nb\n"), (2, 0));
        assert_eq!(lines_added_and_taken(Some("a\n"), "a\n"), (0, 0));
        let file = FileView {
            uri: "file:///p/models/order.txt".into(),
            relative: "models/order.txt".into(),
            line: 12,
            added: 12,
            taken: 12,
            unsaved: true,
            new: false,
        };
        let view = task_view_of(&running_record(), &progress_at_five_of_sixteen(), home())
            .with_files(vec![file]);
        assert_eq!(
            serde_json::to_value(&view).unwrap()["files"][0],
            json!({ "uri": "file:///p/models/order.txt", "relative": "models/order.txt",
                    "line": 12, "added": 12, "taken": 12, "unsaved": true, "new": false })
        );
    }
}
