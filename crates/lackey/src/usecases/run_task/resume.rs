//! Resuming a task that waits on its question: the person's answer starts the same `claude`
//! session again, with what is left of the task's cap.

use std::sync::Arc;

use crate::domain::edits_text::FileEdit;
use crate::domain::log_text::{state_word, title_of, usd};
use crate::domain::prompt::{ResumePlace, agent_rules, answer_message_text};
use crate::domain::task::{OpenQuestion, TaskRecord, TaskState};
use crate::ports::agent::{Session, SessionId, TaskRequest, WayBack};
use crate::usecases::end_task::record_task_end;

use super::start::{StartedTask, TaskRefused, refuse_a_spent_day};
use super::task_deps::{LiveTask, TaskDeps};

/// Below this much left of its cap, in dollars, a task is not resumed: a run would stop at
/// once.
const LEAST_LEFT_TO_RESUME: f64 = 0.05;

/// The person's answer to a waiting task.
#[derive(Debug, Clone)]
pub struct ResumeOrder {
    /// The task's id.
    pub task: String,
    /// The answer, in the person's words.
    pub answer: String,
    /// The person's edits to the task's files since it stopped, when something still holds
    /// the texts the task last saw (the editor's server); `None` when nothing does.
    pub edits_since: Option<Vec<FileEdit>>,
}

/// Why an answer did not resume its task, in the sentence the person is told.
#[derive(Debug, Clone, PartialEq)]
pub enum ResumeRefused {
    /// No task has this id.
    NoSuchTask(String),
    /// The task is not waiting for an answer (it runs, or it ended).
    NotWaiting { task: String, state: TaskState },
    /// Another task is running; one runs at a time.
    Busy { title: String },
    /// Less than $0.05 is left of the task's cap.
    CapSpent { cap: f64 },
    /// The session id on the task's record is not an id (it could be read as a flag), so it is
    /// never passed to the agent.
    SessionUnusable { task: String },
    /// The day's cap is spent, or the agent did not start.
    Refused(TaskRefused),
}

impl ResumeRefused {
    pub fn text(&self) -> String {
        match self {
            ResumeRefused::NoSuchTask(id) => format!("lackey: no task {id}"),
            ResumeRefused::NotWaiting { task, state } => format!(
                "lackey: task {task} is not waiting for an answer (it is {})",
                state_word(*state)
            ),
            ResumeRefused::Busy { title } => {
                format!("lackey: busy with \"{title}\" · send again when it ends")
            }
            ResumeRefused::CapSpent { cap } => format!(
                "lackey: this task has spent its {} · write a new instruction",
                usd(*cap)
            ),
            ResumeRefused::SessionUnusable { task } => format!(
                "lackey: task {task}'s session id is not one claude gives · write a new instruction"
            ),
            ResumeRefused::Refused(refused) => refused.text(),
        }
    }
}

/// Resumes a waiting task with the person's answer.
///
/// 1. Refuses when the task is not waiting, when another task runs (one whose process is gone
///    does not run: it is recorded `interrupted` first), when the day's cap is spent, or when
///    the task has less than $0.05 of its own cap left.
/// 2. Builds the request: a new task's, on the task's session (`Session::Resumed`), with what
///    is left of the cap and of the turns.
/// 3. Builds the first message: the question, the answer in the person's words, the task's
///    files still unsaved, whether the person saved or took back every file while it waited,
///    and the person's edits since it stopped (`answer_message_text`).
/// 4. Records the task `running` with its question cleared, journals the answer, hands the
///    live task to `before_the_agent` (findable by the agent's helpers, its first look given),
///    and starts the agent. The caller follows it as any task: the cap stop, the run's cost
///    from the session's total, one ledger row for the run.
///
/// Example: a task that spent $1.12 and took 14 turns before it parked resumes with
/// `--resume <its session> --max-budget-usd 0.88 --max-turns 46` (a $2 cap, 60 turns).
pub fn resume_task(
    order: &ResumeOrder,
    way_back: WayBack,
    deps: &TaskDeps,
    before_the_agent: impl FnOnce(&Arc<LiveTask>),
) -> Result<StartedTask, ResumeRefused> {
    let (waiting, question, session) = refuse_what_cannot_resume(order, deps)?;
    let request = TaskRequest {
        task: waiting.id.clone(),
        prompt: answer_message_text(&resume_place(&waiting, &question, order, deps)),
        system: agent_rules(deps.editor.writes_land()),
        model: deps.config.model.clone(),
        budget_usd: cap_left(&waiting, deps),
        max_turns: turns_left(&waiting, deps),
        root: deps.root.clone(),
        way_back,
        session: Session::Resumed(session),
    };
    let live = Arc::new(LiveTask::answering(
        running_again(waiting.clone()),
        question,
        deps.clock.now(),
    ));
    let _ = deps.tasks.append(&live.record());
    let _ = deps.journal.write(&live.id, "answer", order.answer.trim());
    before_the_agent(&live);
    match deps.agent.start(&request) {
        Ok(running) => Ok(StartedTask { live, running }),
        Err(why) => {
            // the answer did not reach the agent: the task waits on its question still
            let _ = deps.tasks.append(&waiting);
            Err(ResumeRefused::Refused(TaskRefused::NotStarted(
                why.to_string(),
            )))
        }
    }
}

/// The task, its open question and its session, when everything allows it to resume.
fn refuse_what_cannot_resume(
    order: &ResumeOrder,
    deps: &TaskDeps,
) -> Result<(TaskRecord, OpenQuestion, SessionId), ResumeRefused> {
    let tasks = tasks_no_dead_process_runs(deps)?;
    let task = tasks
        .iter()
        .find(|task| task.id == order.task)
        .ok_or_else(|| ResumeRefused::NoSuchTask(order.task.clone()))?;
    let (Some(question), Some(session), TaskState::Waiting) =
        (&task.question, &task.session_id, task.state)
    else {
        return Err(ResumeRefused::NotWaiting {
            task: task.id.clone(),
            state: task.state,
        });
    };
    if let Some(running) = tasks.iter().find(|other| other.state.agent_runs()) {
        return Err(ResumeRefused::Busy {
            title: title_of(&running.instruction),
        });
    }
    refuse_a_spent_day(deps).map_err(ResumeRefused::Refused)?;
    if cap_left(task, deps) < LEAST_LEFT_TO_RESUME {
        return Err(ResumeRefused::CapSpent {
            cap: deps.config.budget_per_task,
        });
    }
    let session = SessionId::parse(session).ok_or_else(|| ResumeRefused::SessionUnusable {
        task: task.id.clone(),
    })?;
    Ok((task.clone(), question.clone(), session))
}

/// The tasks as they stand, once none is taken as running that no process runs.
///
/// A record says `running` until the process that follows the task writes its end. A process
/// that was killed never does, and its task would keep every answer out for ever (`busy`). So
/// a running or asking task whose process is gone is recorded as a server's start records one:
/// `interrupted`, or `waiting` when it was asking with its question kept. A record that names
/// no process (an older lackey wrote it) is left as it is: it may still run.
///
/// Example: `lackey src/a.py:3 "…"` is killed mid-run and leaves its task `running`; the next
/// `lackey answer` finds process 4242 gone, records that task `interrupted` and goes on.
fn tasks_no_dead_process_runs(deps: &TaskDeps) -> Result<Vec<TaskRecord>, ResumeRefused> {
    let tasks = deps
        .tasks
        .read()
        .map_err(|e| ResumeRefused::Refused(TaskRefused::NotStarted(e.to_string())))?
        .tasks;
    let as_it_stands = |task: TaskRecord| match left_by_a_dead_process(&task, deps) {
        Some(state) => record_task_end(&task, state, deps.tasks.as_ref(), deps.clock.as_ref()),
        None => task,
    };
    Ok(tasks.into_iter().map(as_it_stands).collect())
}

/// The state a task is left in by a process that is gone; `None` when its process runs or
/// cannot be looked up, when it names none, or when no agent was running it.
fn left_by_a_dead_process(task: &TaskRecord, deps: &TaskDeps) -> Option<TaskState> {
    let runner = task.runner.filter(|_| task.state.agent_runs())?;
    if (deps.process_ended)(runner) {
        task.after_its_runner_ended()
    } else {
        None
    }
}

/// What is left of the task's cap after its earlier runs, in dollars.
fn cap_left(task: &TaskRecord, deps: &TaskDeps) -> f64 {
    (deps.config.budget_per_task - task.cost_usd).max(0.0)
}

/// What is left of the task's turns; at least one, since `--max-turns 0` is no limit at all.
fn turns_left(task: &TaskRecord, deps: &TaskDeps) -> u32 {
    deps.config.max_turns.saturating_sub(task.turns).max(1)
}

fn resume_place(
    task: &TaskRecord,
    question: &OpenQuestion,
    order: &ResumeOrder,
    deps: &TaskDeps,
) -> ResumePlace {
    ResumePlace {
        question: question.text.clone(),
        answer: order.answer.clone(),
        unsaved: deps.editor.files_not_saved_named(task),
        edits_since: order.edits_since.as_ref().map(|edits| {
            edits
                .iter()
                .filter(|edit| deps.fences.allows(&deps.root.join(&edit.path)))
                .cloned()
                .collect()
        }),
        files_settled: task.files_settled,
    }
}

/// The task as it stands once it runs again, followed by this process: its question answered,
/// no end yet.
fn running_again(task: TaskRecord) -> TaskRecord {
    TaskRecord {
        state: TaskState::Running,
        runner: Some(std::process::id()),
        question: None,
        ended: None,
        note: None,
        ..task
    }
}
