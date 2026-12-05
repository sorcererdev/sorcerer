//! A task: one instruction the person accepted, run by one agent session, and its record.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use sorcerer_core::domain::fnv::fnv64;

use crate::domain::own_writes::WrittenTexts;
use crate::domain::placement::ReplyPlace;
use crate::domain::session_spend::SessionSpend;
use crate::domain::token_cost::Pricing;

/// The record's shape; a line of another version is skipped when read.
pub const TASK_RECORD_VERSION: u32 = 1;

/// Where a task is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskState {
    /// The agent is working.
    Running,
    /// The agent is waiting for the person to answer a question.
    Asking,
    /// The agent's run ended with a question open: nothing runs or spends, and the person's
    /// answer, whenever it comes, resumes the same session.
    Waiting,
    /// The agent finished its turn.
    Done,
    /// The agent failed (the program could not start, or it said it failed).
    Failed,
    /// The person stopped it.
    Stopped,
    /// The server ended while it ran (found at the next start).
    Interrupted,
    /// The person took its changes back.
    Undone,
    /// The person saved what it changed.
    Kept,
}

impl TaskState {
    /// Whether an agent works on the task now: running or asking.
    pub fn agent_runs(self) -> bool {
        matches!(self, TaskState::Running | TaskState::Asking)
    }

    /// Whether the task can change nothing more: no agent runs it and none will (a waiting
    /// task is resumed by its answer).
    pub fn is_over(self) -> bool {
        !self.agent_runs() && self != TaskState::Waiting
    }
}

/// What the person did with every file a task changed: saved them all, or took them back.
///
/// It is the task's end when the task is over (`kept`, `undone`). A task that waits on its
/// question keeps waiting, and its record keeps this beside it for the end that comes later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FilesSettled {
    /// Every file is saved.
    Kept,
    /// Every file is back to its text before the task.
    Undone,
}

impl FilesSettled {
    /// The state a task that is over ends in.
    pub fn end_state(self) -> TaskState {
        match self {
            FilesSettled::Kept => TaskState::Kept,
            FilesSettled::Undone => TaskState::Undone,
        }
    }
}

/// A question the agent asked that the person has not answered yet, kept on the task's record
/// so it outlives the run that asked it (and the server).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenQuestion {
    pub id: String,
    /// The question, in the agent's words, any length.
    pub text: String,
    /// The answers it offered, none or two to four.
    pub options: Vec<String>,
    /// The answer it would take, when it named one.
    pub default: Option<String>,
    /// Where the question was placed: under the instruction, in the task's note, or waiting on
    /// the instruction's line (Jev could not be asked). A line written before questions were
    /// placed reads as waiting on its mark.
    #[serde(default)]
    pub placed: ReplyPlace,
}

/// One file a task changed: its path relative to the root, written with `/`, and whether the
/// task created it. Its text before is kept beside the journal (`tasks/<id>/before/<path>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskFile {
    pub path: String,
    pub new: bool,
}

/// One line of `tasks.jsonl`: a task as it stood at one moment. A task is written again at each
/// change of state, so the last line of an id is the task now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskRecord {
    pub version: u32,
    pub id: String,
    /// What the person asked for, in their words (the region's text).
    pub instruction: String,
    /// Where it was asked: the file (relative, `/`) and the line, from 1.
    pub file: String,
    pub line: u32,
    /// The agent's session, so a later version can resume it.
    pub session_id: Option<String>,
    pub state: TaskState,
    pub files: Vec<TaskFile>,
    /// What the task spent over all its runs, in dollars (an estimate on a subscription).
    pub cost_usd: f64,
    /// The agent's turns over all its runs.
    pub turns: u32,
    /// Where the task's session stands in money, so the next run counts only its own cost.
    /// A line written before there was one reads as a session with nothing reported.
    #[serde(default)]
    pub session_spend: SessionSpend,
    /// Whether `cost_usd` counts a call on a model with no known price at the dearest known
    /// price (`unknownCountedHigh`), so the done message and the task's view say so. A line
    /// written before there was one reads `known`.
    #[serde(default)]
    pub pricing: Pricing,
    /// The question the task waits on, if any; a line written before there were any has none.
    #[serde(default)]
    pub question: Option<OpenQuestion>,
    /// Whether the person saved or took back every file the task changed while the task was
    /// not over (it waited on its question); a line written before there was one says neither.
    #[serde(default)]
    pub files_settled: Option<FilesSettled>,
    /// The process that follows the task's run and writes its end (its process id), so a task
    /// left `running` by a process that was killed is not taken as running for ever. A line
    /// written before there was one names none.
    #[serde(default)]
    pub runner: Option<u32>,
    /// The earlier task this one carries on, whose session it resumed; none for a task that
    /// began its own session, and on a line written before there was one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continues: Option<String>,
    /// When its first run started.
    pub started: DateTime<Utc>,
    pub ended: Option<DateTime<Utc>>,
    /// The seconds its runs that have ended took, the waits between them left out: a task that
    /// ran 4 minutes, waited an hour on its question and then ran 2 more has 360. A line written
    /// before there was one reads 0.
    #[serde(default)]
    pub seconds_run: u64,
    /// A short remark: why it failed, what the agent said last.
    pub note: Option<String>,
    /// The texts the agent wrote, by file (keys, not the texts: `TextKey`), so a resumed run
    /// may write over its own unsaved writes. Emptied when claude compacts the conversation.
    #[serde(default, skip_serializing_if = "WrittenTexts::is_empty")]
    pub written_texts: WrittenTexts,
}

impl TaskRecord {
    /// A task that has just started.
    pub fn started(id: &str, instruction: &str, file: &str, line: u32, at: DateTime<Utc>) -> Self {
        TaskRecord {
            version: TASK_RECORD_VERSION,
            id: id.to_string(),
            instruction: instruction.to_string(),
            file: file.to_string(),
            line,
            session_id: None,
            state: TaskState::Running,
            files: Vec::new(),
            cost_usd: 0.0,
            turns: 0,
            session_spend: SessionSpend::default(),
            pricing: Pricing::Known,
            question: None,
            files_settled: None,
            runner: None,
            continues: None,
            started: at,
            ended: None,
            seconds_run: 0,
            note: None,
            written_texts: Default::default(),
        }
    }

    /// The record with the process that follows its run named.
    pub fn run_by(self, runner: u32) -> Self {
        TaskRecord {
            runner: Some(runner),
            ..self
        }
    }

    /// What a process that ended while the task ran leaves it as: a server's task, found at
    /// the next start, or a killed command's, found by the next answer. `None` when it is to
    /// be left as it is.
    ///
    /// A running task is `interrupted`. One asking with its question kept and a session to
    /// resume is `waiting`, so the answer still resumes it; an asking task without both is
    /// `interrupted`. A waiting task stays waiting: nothing ran.
    pub fn after_its_runner_ended(&self) -> Option<TaskState> {
        let resumable = self.session_id.is_some() && self.question.is_some();
        match self.state {
            TaskState::Running => Some(TaskState::Interrupted),
            TaskState::Asking if resumable => Some(TaskState::Waiting),
            TaskState::Asking => Some(TaskState::Interrupted),
            _ => None,
        }
    }

    /// The record once the person has saved, or taken back, every file the task changed.
    ///
    /// A task that is over ends there: `kept` or `undone`. A task that is not over keeps its
    /// state, so a waiting task still waits on its question and its answer still resumes it:
    /// only an answer, a dismiss or a stop ends a wait. Its record says how the files were
    /// settled, for that later end.
    ///
    /// Example: a `done` task whose 3 files are saved is `kept`, ended now; a `waiting` task
    /// whose 3 files are saved is still `waiting`, with its question and `files_settled: kept`.
    pub fn with_files_settled(self, settled: FilesSettled, now: DateTime<Utc>) -> TaskRecord {
        if self.state.is_over() {
            TaskRecord {
                state: settled.end_state(),
                ended: self.ended.or(Some(now)),
                ..self
            }
        } else {
            TaskRecord {
                files_settled: Some(settled),
                ..self
            }
        }
    }

    /// The state a run's end leaves the task in, from the state the run ended in.
    ///
    /// An end that is over takes how the person settled the task's files while it waited:
    /// `kept` or `undone`, since no file waits on them any more. A run that wrote a file has no
    /// settled files left (`LiveTask::changed_file`), so it ends as it ended; so does an end
    /// that waits again.
    ///
    /// Example: a task whose 3 files were saved while it waited is answered and ends `done`
    /// having written nothing more: it is `kept`. Had the run written a fourth file, it would be
    /// `done`, and saving that file keeps it.
    pub fn ends_in(&self, state: TaskState) -> TaskState {
        match self.files_settled {
            Some(settled) if state.is_over() => settled.end_state(),
            _ => state,
        }
    }

    /// How long it ran, in seconds; up to `now` while it runs.
    pub fn seconds(&self, now: DateTime<Utc>) -> f64 {
        let end = self.ended.unwrap_or(now);
        (end - self.started).num_milliseconds().max(0) as f64 / 1000.0
    }
}

/// Everything read back from `tasks.jsonl`: the last line of each task, oldest task first, and
/// how many lines did not read.
#[derive(Debug, Default, Clone)]
pub struct TaskRows {
    pub tasks: Vec<TaskRecord>,
    pub skipped: usize,
}

/// The last record of each task, in the order the tasks started.
///
/// Example: lines `a running`, `b running`, `a done` give `a done`, `b running`.
pub fn latest_of_each(records: Vec<TaskRecord>) -> Vec<TaskRecord> {
    records.into_iter().fold(Vec::new(), |mut latest, record| {
        match latest
            .iter_mut()
            .find(|known: &&mut TaskRecord| known.id == record.id)
        {
            Some(known) => *known = record,
            None => latest.push(record),
        }
        latest
    })
}

/// A task's id: `t` and eight hex digits from the time and the instruction, so two tasks never
/// share one by chance.
///
/// Example: `t3f9a01c2`.
pub fn task_id(at: DateTime<Utc>, instruction: &str) -> String {
    let seed = format!(
        "{}\n{instruction}",
        at.timestamp_nanos_opt().unwrap_or_default()
    );
    format!("t{:08x}", fnv64(seed.as_bytes()) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(seconds, 0).unwrap()
    }

    #[test]
    fn the_last_line_of_a_task_is_the_task_now() {
        let a = TaskRecord::started("a", "do a", "x.txt", 1, at(0));
        let b = TaskRecord::started("b", "do b", "x.txt", 2, at(1));
        let a_done = TaskRecord {
            state: TaskState::Done,
            ..a.clone()
        };
        let latest = latest_of_each(vec![a, b, a_done]);
        assert_eq!(latest.len(), 2);
        assert_eq!(
            (latest[0].id.as_str(), latest[0].state),
            ("a", TaskState::Done)
        );
        assert_eq!(latest[1].id, "b");
    }

    #[test]
    fn ids_differ_by_time_and_instruction() {
        let one = task_id(at(0), "refuse late cancellations");
        assert_eq!(one.len(), 9);
        assert!(one.starts_with('t'));
        assert_ne!(one, task_id(at(1), "refuse late cancellations"));
        assert_ne!(one, task_id(at(0), "something else"));
    }

    #[test]
    fn only_running_asking_and_waiting_are_not_over() {
        assert!(!TaskState::Running.is_over());
        assert!(!TaskState::Asking.is_over());
        assert!(!TaskState::Waiting.is_over());
        assert!(!TaskState::Waiting.agent_runs());
        assert!(TaskState::Done.is_over());
        assert!(TaskState::Interrupted.is_over());
    }

    fn question() -> OpenQuestion {
        OpenQuestion {
            id: "q1".into(),
            text: "Rename the orders table too?".into(),
            options: vec!["rename the table".into(), "keep the table".into()],
            default: Some("keep the table".into()),
            placed: ReplyPlace::Inline {
                written: "# lackey asks: Rename the orders table too?\n".into(),
            },
        }
    }

    #[test]
    fn a_server_that_ended_leaves_running_interrupted_and_a_kept_question_waiting() {
        let task = |state, session: Option<&str>, question: Option<OpenQuestion>| TaskRecord {
            state,
            session_id: session.map(String::from),
            question,
            ..TaskRecord::started("t", "do it", "a.txt", 1, at(0))
        };
        let after = |task: TaskRecord| task.after_its_runner_ended();
        assert_eq!(
            after(task(TaskState::Running, Some("s"), None)),
            Some(TaskState::Interrupted)
        );
        assert_eq!(
            after(task(TaskState::Asking, Some("s"), Some(question()))),
            Some(TaskState::Waiting)
        );
        assert_eq!(
            after(task(TaskState::Asking, None, Some(question()))),
            Some(TaskState::Interrupted)
        );
        assert_eq!(
            after(task(TaskState::Asking, Some("s"), None)),
            Some(TaskState::Interrupted)
        );
        assert_eq!(
            after(task(TaskState::Waiting, Some("s"), Some(question()))),
            None
        );
        assert_eq!(after(task(TaskState::Done, Some("s"), None)), None);
    }

    #[test]
    fn a_question_written_before_questions_were_placed_waits_on_its_mark() {
        let line = r#"{"id":"q1","text":"Rename it?","options":[],"default":null}"#;
        let question: OpenQuestion = serde_json::from_str(line).unwrap();
        assert_eq!(question.placed, ReplyPlace::WaitsOnItsMark);
    }

    #[test]
    fn saving_every_file_ends_a_finished_task_kept_and_leaves_a_waiting_one_waiting() {
        let task = |state| TaskRecord {
            state,
            session_id: Some("s".into()),
            question: (state == TaskState::Waiting).then(question),
            ..TaskRecord::started("t", "do it", "a.txt", 1, at(0))
        };
        let done = task(TaskState::Done).with_files_settled(FilesSettled::Kept, at(9));
        assert_eq!(
            (done.state, done.ended, done.files_settled),
            (TaskState::Kept, Some(at(9)), None)
        );
        let waiting = task(TaskState::Waiting).with_files_settled(FilesSettled::Undone, at(9));
        assert_eq!(waiting.state, TaskState::Waiting);
        assert_eq!(waiting.question, Some(question()));
        assert_eq!(waiting.ended, None);
        assert_eq!(waiting.files_settled, Some(FilesSettled::Undone));
    }

    #[test]
    fn a_run_that_ends_over_takes_how_its_files_were_settled_while_it_waited() {
        let settled = |files_settled| TaskRecord {
            files_settled,
            ..TaskRecord::started("t", "do it", "a.txt", 1, at(0))
        };
        let kept = settled(Some(FilesSettled::Kept));
        assert_eq!(kept.ends_in(TaskState::Done), TaskState::Kept);
        assert_eq!(kept.ends_in(TaskState::Waiting), TaskState::Waiting);
        let undone = settled(Some(FilesSettled::Undone));
        assert_eq!(undone.ends_in(TaskState::Stopped), TaskState::Undone);
        assert_eq!(settled(None).ends_in(TaskState::Done), TaskState::Done);
    }

    #[test]
    fn a_line_written_before_session_spend_and_questions_still_reads() {
        let line = r#"{"version":1,"id":"t1","instruction":"do it","file":"a.txt","line":1,"session_id":"s1","state":"done","files":[],"cost_usd":0.5,"turns":3,"started":"2026-11-26T20:00:00Z","ended":null,"note":null}"#;
        let record: TaskRecord = serde_json::from_str(line).unwrap();
        assert_eq!(record.session_spend, SessionSpend::default());
        assert_eq!(record.question, None);
        let waiting = TaskRecord {
            state: TaskState::Waiting,
            question: Some(question()),
            ..record
        };
        let again: TaskRecord =
            serde_json::from_str(&serde_json::to_string(&waiting).unwrap()).unwrap();
        assert_eq!(again, waiting);
    }
}
