//! A task as an editor draws it: the one object the language server sends as `sorcerer/task`
//! and answers to `lackey.taskState`. The server writes every sentence in it; an editor only
//! ticks the clock from `startedAt` and picks the colours. In the JSON's own camelCase:
//!
//! ```json
//! { "task": "t3f9a01c2", "title": "rename Order to Purchase",
//!   "state": "running", "standing": "working",
//!   "text": "5 of 16 · writing invoice.txt (212 lines) · $0.61",
//!   "startedAt": "2026-12-03T22:14:05Z", "earlierSeconds": 0,
//!   "spentUsd": 0.61, "capUsd": 2.0, "pricing": "known",
//!   "home": { "uri": "file:///p/models/order.txt", "line": 11 },
//!   "steps": [ { "text": "models/order.txt", "state": "done" } ],
//!   "question": null,
//!   "files": [ { "uri": "file:///p/models/order.txt", "relative": "models/order.txt",
//!                "line": 12, "added": 12, "taken": 12, "saved": "unsaved", "new": false } ],
//!   "journal": [ { "seconds": 242, "kind": "said", "text": "Now the billing package." } ] }
//! ```
//!
//! Lines count from 0, as in `sorcerer/working`. `startedAt` is this run's start and
//! `earlierSeconds` what the task's earlier runs took; an editor ticks the clock only while the
//! agent runs (`state` is `running` or `asking`), and otherwise shows `earlierSeconds`, which
//! then holds every run's.

use chrono::{DateTime, Utc};
use serde::Serialize;
use similar::{ChangeTag, TextDiff};

use crate::domain::plan::Step;
use crate::domain::status::{Standing, TaskProgress, progress_text};
use crate::domain::task::{TaskRecord, TaskState};
use crate::domain::token_cost::Pricing;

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
    /// When this run of the task started; the editor ticks its clock from it while the agent
    /// runs.
    pub started_at: DateTime<Utc>,
    /// While the agent runs, the seconds of the task's earlier runs, added to the clock (0 in
    /// its first run); once its run has ended (done, or waiting on its question), the seconds
    /// of all its runs, which is the clock.
    pub earlier_seconds: u64,
    /// What the task has spent, every run of it, in dollars.
    pub spent_usd: f64,
    /// What it may spend, in dollars.
    pub cap_usd: f64,
    /// `unknownCountedHigh` when a model the task used has no known price, so its calls are
    /// counted at the dearest known price: an editor that shows `spentUsd` adds `(price
    /// unknown, counted high)` after it. `known` otherwise. While the agent runs it is the
    /// line's; once the run has ended, the record's.
    pub pricing: Pricing,
    /// Where it was asked: the instruction's line, which its mark stays on.
    pub home: Place,
    /// The agent's list of steps, in its order; empty when it keeps none.
    pub steps: Vec<Step>,
    /// The question it waits on, if any.
    pub question: Option<QuestionView>,
    /// Every file it wrote, in the order it first wrote them.
    pub files: Vec<FileView>,
    /// Every entry of its journal, oldest first.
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
    /// Whether the task's text in it is saved: `saved`, `unsaved`, or `closedUnsaved`.
    pub saved: FileSaved,
    /// Whether the task created it.
    pub new: bool,
}

/// Where the task's text in a file stands. A task never saves: the person does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FileSaved {
    /// Saved since the task last wrote it (or the task was undone).
    Saved,
    /// The editor holds the task's last write, not saved yet: a save keeps it.
    Unsaved,
    /// The file was closed without saving the task's last write, so that change is lost: the
    /// disk has what was there before it, and there is no buffer to save. It is not counted as
    /// not saved. A later write of the task makes it `Unsaved` again.
    ClosedUnsaved,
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

impl QuestionView {
    /// The question a parked task waits on, from its record: nobody waits on a line for it any
    /// more (that wait lasts two minutes), but the task does, so the view still names it, at
    /// the instruction's line (`home`), where the task was asked. `None` for a task that is not
    /// waiting, or waits on no question.
    ///
    /// Example: a task waiting on "Refuse at two hours, or at one?", asked at line 12 of
    /// `models/order.txt`, shows that question at `models/order.txt`, line 11 from 0.
    pub fn parked(record: &TaskRecord, home: &Place) -> Option<QuestionView> {
        if record.state != TaskState::Waiting {
            return None;
        }
        record.question.as_ref().map(|question| QuestionView {
            text: question.text.clone(),
            uri: home.uri.clone(),
            line: home.line,
            in_note: false,
        })
    }
}

/// One entry of the journal, as the editor shows it: when, from the task's start, and what.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JournalLine {
    pub seconds: u64,
    /// `said`, `step done` or `tool`.
    pub kind: String,
    pub text: String,
}

/// A task's journal as the view carries it: every entry, oldest first. The journal file has
/// the same entries with more (tool inputs, the question and the answer); an editor that cannot
/// show them all folds the older ones.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JournalLines {
    lines: Vec<JournalLine>,
}

impl JournalLines {
    /// The journal with one more entry, last.
    ///
    /// Example: a journal of entries `0`, `1` with `2` pushed holds `0`, `1`, `2`.
    pub fn push(&self, line: JournalLine) -> JournalLines {
        let lines = self
            .lines
            .iter()
            .cloned()
            .chain(std::iter::once(line))
            .collect();
        JournalLines { lines }
    }

    pub fn lines(&self) -> &[JournalLine] {
        &self.lines
    }
}

/// The view of a task from its record (id, state, the spend and seconds once its run has
/// ended), what it last said about itself (title, steps, text, spend while it runs, cap,
/// standing), when this run started and where it was asked. Its files, journal and question are added with [`TaskView::with_files`],
/// [`TaskView::with_journal`] and [`TaskView::asking`].
///
/// Example: a running task at 5 of 16 steps that has spent $0.61 of $2.00 is `state: running`,
/// `standing: working`, `text: 5 of 16 · writing invoice.txt · $0.61`, `spentUsd: 0.61`,
/// `capUsd: 2.0`.
pub fn task_view_of(
    record: &TaskRecord,
    progress: &TaskProgress,
    run_started: DateTime<Utc>,
    home: Place,
) -> TaskView {
    let runs = record.state.agent_runs();
    TaskView {
        task: record.id.clone(),
        title: progress.title.clone(),
        state: record.state,
        standing: standing_of(record, progress),
        text: progress_text(progress),
        started_at: run_started,
        earlier_seconds: if runs {
            progress.earlier_seconds
        } else {
            record.seconds_run
        },
        spent_usd: if runs {
            progress.spent_usd
        } else {
            record.cost_usd
        },
        cap_usd: progress.cap_usd,
        pricing: if runs {
            progress.pricing
        } else {
            record.pricing
        },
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

    pub fn with_journal(self, journal: &JournalLines) -> TaskView {
        TaskView {
            journal: journal.lines().to_vec(),
            ..self
        }
    }

    pub fn asking(self, question: Option<QuestionView>) -> TaskView {
        TaskView { question, ..self }
    }

    /// The text of a task whose run has ended is what that end said: its done message
    /// (`lackey: done · rename Order · 16 files, 14 not saved · $1.71 · 12m40s`), or the
    /// message of a task now waiting on its question.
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
    if matches!(record.state, TaskState::Asking | TaskState::Waiting) {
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

    fn first_run_start() -> DateTime<Utc> {
        running_record().started
    }

    fn home() -> Place {
        Place {
            uri: "file:///p/models/order.txt".into(),
            line: 11,
        }
    }

    #[test]
    fn the_view_names_title_state_spend_and_cap() {
        let view = task_view_of(
            &running_record(),
            &progress_at_five_of_sixteen(),
            first_run_start(),
            home(),
        );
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
        assert_eq!(sent["pricing"], "known");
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
        let ended = task_view_of(
            &done,
            &progress_at_five_of_sixteen(),
            first_run_start(),
            home(),
        )
        .ended_with("lackey: done \u{b7} rename Order to Purchase");
        assert_eq!(ended.standing, TaskStanding::Ended);
        assert_eq!(ended.spent_usd, 0.71);
        assert_eq!(ended.text, "lackey: done \u{b7} rename Order to Purchase");
        assert_eq!(ended.pricing, Pricing::Known);
        let counted_high = TaskRecord {
            pricing: Pricing::UnknownCountedHigh,
            ..done.clone()
        };
        let ended_high = task_view_of(
            &counted_high,
            &progress_at_five_of_sixteen(),
            first_run_start(),
            home(),
        );
        assert_eq!(ended_high.pricing, Pricing::UnknownCountedHigh);

        // a spend counted on a model with no known price says so while the agent runs
        let counted_high = TaskProgress {
            pricing: Pricing::UnknownCountedHigh,
            ..progress_at_five_of_sixteen()
        };
        let sent = serde_json::to_value(task_view_of(
            &running_record(),
            &counted_high,
            first_run_start(),
            home(),
        ))
        .unwrap();
        assert_eq!(sent["pricing"], "unknownCountedHigh");
        assert!(
            sent["text"]
                .as_str()
                .unwrap()
                .ends_with("$0.61 (price unknown, counted high)")
        );

        // a question asked is waited on, whatever the line said last
        let asking = TaskRecord {
            state: TaskState::Asking,
            ..running_record()
        };
        let view = task_view_of(
            &asking,
            &progress_at_five_of_sixteen(),
            first_run_start(),
            home(),
        );
        assert_eq!(
            serde_json::to_value(view.standing).unwrap(),
            "waitingForAnswer"
        );
    }

    #[test]
    fn a_file_being_written_shows_its_lines_so_far_in_the_views_text() {
        let composing = TaskProgress {
            detail: Some("212 lines".into()),
            ..progress_at_five_of_sixteen()
        };
        let view = task_view_of(&running_record(), &composing, first_run_start(), home());
        assert_eq!(
            view.text,
            "5 of 16 \u{b7} writing invoice.txt (212 lines) \u{b7} $0.61"
        );
    }

    #[test]
    fn a_parked_task_names_its_question_at_the_instruction() {
        let home = Place {
            uri: "file:///p/models/order.txt".into(),
            line: 11,
        };
        let question = crate::domain::task::OpenQuestion {
            id: "q1".into(),
            text: "Refuse at two hours, or at one?".into(),
            options: Vec::new(),
            default: None,
            placed: Default::default(),
        };
        let waiting = TaskRecord {
            state: TaskState::Waiting,
            question: Some(question.clone()),
            ..running_record()
        };
        assert_eq!(
            QuestionView::parked(&waiting, &home),
            Some(QuestionView {
                text: "Refuse at two hours, or at one?".into(),
                uri: "file:///p/models/order.txt".into(),
                line: 11,
                in_note: false,
            })
        );
        let done = TaskRecord {
            state: TaskState::Done,
            ..waiting
        };
        assert_eq!(QuestionView::parked(&done, &home), None);
    }

    #[test]
    fn a_resumed_task_carries_its_earlier_seconds() {
        // ran 10 minutes, waited on its question, and was answered at 23:30
        let answered: DateTime<Utc> = "2026-12-03T23:30:00Z".parse().unwrap();
        let resumed = TaskProgress {
            earlier_seconds: 600,
            ..progress_at_five_of_sixteen()
        };
        let view = task_view_of(&running_record(), &resumed, answered, home());
        let sent = serde_json::to_value(&view).unwrap();
        assert_eq!(sent["earlierSeconds"], 600);
        assert_eq!(
            sent["startedAt"], "2026-12-03T23:30:00Z",
            "this run's start"
        );
        let first_run = task_view_of(
            &running_record(),
            &progress_at_five_of_sixteen(),
            first_run_start(),
            home(),
        );
        assert_eq!(first_run.earlier_seconds, 0);

        // parked again on a question after 2 more minutes: the clock stands at every run's
        // seconds, the task waits for its answer, and its text is what the pause said
        let waiting = TaskRecord {
            state: TaskState::Waiting,
            seconds_run: 720,
            cost_usd: 0.9,
            ..running_record()
        };
        let parked = task_view_of(&waiting, &resumed, answered, home())
            .ended_with("lackey: waiting for your answer");
        assert_eq!(parked.earlier_seconds, 720);
        assert_eq!(parked.spent_usd, 0.9);
        assert_eq!(parked.standing, TaskStanding::WaitingForAnswer);
        assert_eq!(parked.text, "lackey: waiting for your answer");
    }

    #[test]
    fn the_journal_keeps_every_entry_in_order() {
        let line = |n: u64| JournalLine {
            seconds: n,
            kind: "said".into(),
            text: format!("sentence {n}"),
        };
        let tail = (0..300).fold(JournalLines::default(), |tail, n| tail.push(line(n)));
        assert_eq!(tail.lines().len(), 300);
        assert_eq!(tail.lines()[0], line(0));
        assert_eq!(tail.lines()[299], line(299));
        let view = task_view_of(
            &running_record(),
            &progress_at_five_of_sixteen(),
            first_run_start(),
            home(),
        )
        .with_journal(&tail);
        let sent = serde_json::to_value(&view).unwrap();
        assert_eq!(
            sent["journal"][299],
            json!({ "seconds": 299, "kind": "said", "text": "sentence 299" })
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
            saved: FileSaved::Unsaved,
            new: false,
        };
        let view = task_view_of(
            &running_record(),
            &progress_at_five_of_sixteen(),
            first_run_start(),
            home(),
        )
        .with_files(vec![file]);
        assert_eq!(
            serde_json::to_value(&view).unwrap()["files"][0],
            json!({ "uri": "file:///p/models/order.txt", "relative": "models/order.txt",
                    "line": 12, "added": 12, "taken": 12, "saved": "unsaved", "new": false })
        );
        assert_eq!(
            serde_json::to_value(FileSaved::ClosedUnsaved).unwrap(),
            "closedUnsaved"
        );
    }
}
