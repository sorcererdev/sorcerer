//! Starting a task: the day's cap, the record, the first message, the agent.

use std::sync::Arc;

use chrono::{DateTime, Utc};

use sorcerer_core::domain::generated_regions::generated_regions_line;

use crate::domain::budget::{day_allows, spent_today};
use crate::domain::continuing::task_to_continue;
use crate::domain::edits_text::{FileEdit, unsaved_edits_text};
use crate::domain::log_text::usd;
use crate::domain::prompt::{TaskPlace, agent_rules, task_prompt};
use crate::domain::session_spend::SessionSpend;
use crate::domain::task::{TaskRecord, TaskState, task_id};
use crate::ports::agent::{Running, Session, SessionId, TaskRequest, WayBack};

use super::finish::SESSION_GONE_NOTE;
use super::task_deps::{LiveTask, TaskDeps};

/// What the person asked for and where.
#[derive(Debug, Clone)]
pub struct TaskOrder {
    /// The instruction in their words.
    pub instruction: String,
    /// The file, relative to the root with `/`, its text now, and the line, from 1.
    pub file: String,
    pub text: String,
    pub line: u32,
    /// The open files whose editor text is not their disk text.
    pub unsaved: Vec<FileEdit>,
}

/// A task that started: its shared state, and the agent running it.
pub struct StartedTask {
    pub live: Arc<LiveTask>,
    pub running: Box<dyn Running>,
}

/// Why a task did not start, in the sentence the person is told.
#[derive(Debug, Clone, PartialEq)]
pub enum TaskRefused {
    DaySpent {
        spent: f64,
        cap: f64,
    },
    /// The agent could not be started (no `claude`, a ledger that cannot be read).
    NotStarted(String),
    /// The instruction is in a file the fences keep from every model (`.env`).
    Fenced(String),
    /// The earlier task cannot be carried on (it is gone, it did not finish its turn, it is not
    /// the latest task asked in the instruction's file, or its session is not one claude
    /// gives): the person can do the instruction as a new task.
    CannotContinue {
        task: String,
    },
}

impl TaskRefused {
    pub fn text(&self) -> String {
        match self {
            TaskRefused::DaySpent { spent, cap } => format!(
                "lackey: today's budget is spent ({} of {}); [lackey] budget_per_day raises it",
                usd(*spent),
                usd(*cap)
            ),
            TaskRefused::NotStarted(why) => format!("lackey: the task did not start: {why}"),
            TaskRefused::Fenced(file) => {
                format!("lackey: {file} is fenced; no task starts in it")
            }
            TaskRefused::CannotContinue { task } => {
                format!("lackey: task {task} cannot be continued · do this as a new task")
            }
        }
    }
}

/// Starts a task on a session of its own.
///
/// 1. Refuses when the day's budget is spent, or the instruction is in a fenced file.
/// 2. Records it `running` and journals the instruction.
/// 3. Builds its first message: the instruction, where it was written, the unit around it,
///    scry's open findings near it, the project's rules, the editor's unsaved edits (a fenced
///    file's are left out).
/// 4. Hands the live task to `before_the_agent`, which makes it findable by the agent's
///    helpers (and gives it its first look) before the agent can call back.
/// 5. Starts the agent, whose helper processes come back through `way_back`; a failure to start
///    is recorded `failed`.
///
/// Example: an agent whose first act is a `write_file` reaches the server while `start`
/// returns; its request finds the task because step 4 ran first, where it used to be answered
/// `no task t0`.
pub fn start_task(
    order: &TaskOrder,
    way_back: WayBack,
    deps: &TaskDeps,
    before_the_agent: impl FnOnce(&Arc<LiveTask>),
) -> Result<StartedTask, TaskRefused> {
    begin_task(order, Beginning::Fresh, way_back, deps, before_the_agent)
}

/// Starts a task that carries on an earlier one (R12): a new task, with its own record and its
/// own full cap, on the earlier task's session, which it resumes with every fence passed again.
///
/// Its spend is counted from the session's running total at the moment it starts (the earlier
/// task's `SessionSpend`), so what the earlier task spent is not counted against it; the day's
/// cap holds as for any task. Refused as [`start_task`] is, and when the earlier task is gone,
/// did not finish its turn (`done` or `kept`), is not the latest task asked in the file the
/// instruction is written in, or has no session claude gives.
///
/// Example: a task that cost $1.71 left its session's total at $1.71; the instruction that
/// continues it starts with `--resume <that session> --max-budget-usd 2`, and when its run
/// reports a session total of $2.21 it has cost $0.50.
pub fn continue_task(
    order: &TaskOrder,
    earlier: &str,
    way_back: WayBack,
    deps: &TaskDeps,
    before_the_agent: impl FnOnce(&Arc<LiveTask>),
) -> Result<StartedTask, TaskRefused> {
    let beginning = carried_on(earlier, &order.file, deps)?;
    begin_task(order, beginning, way_back, deps, before_the_agent)
}

/// Whether a task begins its own session or carries an earlier one on.
enum Beginning {
    Fresh,
    Continues {
        earlier: Box<TaskRecord>,
        session: SessionId,
    },
}

impl Beginning {
    /// The task's first record: a new task's, and for one that carries another on, the
    /// earlier task's session and where its spend stands.
    fn record(&self, order: &TaskOrder, now: DateTime<Utc>) -> TaskRecord {
        let started = TaskRecord::started(
            &task_id(now, &order.instruction),
            &order.instruction,
            &order.file,
            order.line,
            now,
        )
        .run_by(std::process::id());
        match self {
            Beginning::Fresh => started,
            Beginning::Continues { earlier, .. } => TaskRecord {
                session_id: earlier.session_id.clone(),
                session_spend: earlier.session_spend,
                continues: Some(earlier.id.clone()),
                ..started
            },
        }
    }

    fn session(&self) -> Session {
        match self {
            Beginning::Fresh => Session::New,
            Beginning::Continues { session, .. } => Session::Resumed(session.clone()),
        }
    }
}

/// The earlier task to carry on, when it can be: it is the task a new instruction in `file`, the
/// file the instruction is written in, would continue now (the latest asked there, and it
/// finished its turn: `task_to_continue`), its session is one claude gives, and the session is
/// free and still there (`SessionNow`).
///
/// Example: a continue that names a region in `b.py` and a task asked in `a.py` is refused,
/// because the task is not `b.py`'s.
fn carried_on(earlier: &str, file: &str, deps: &TaskDeps) -> Result<Beginning, TaskRefused> {
    let cannot = || TaskRefused::CannotContinue {
        task: earlier.to_string(),
    };
    let tasks = deps
        .tasks
        .read()
        .map_err(|e| TaskRefused::NotStarted(e.to_string()))?
        .tasks;
    let task = task_to_continue(&tasks, file)
        .filter(|task| task.id == earlier)
        .ok_or_else(cannot)?;
    let session = task
        .session_id
        .as_deref()
        .and_then(SessionId::parse)
        .ok_or_else(cannot)?;
    let SessionNow::Free(spend) = SessionNow::of(&tasks, task) else {
        return Err(cannot());
    };
    Ok(Beginning::Continues {
        earlier: Box::new(TaskRecord {
            session_spend: spend,
            ..task.clone()
        }),
        session,
    })
}

/// Where the session of a finished task stands now, over every task that ran on it: the
/// finished task itself, and each task that carried it on since.
enum SessionNow {
    /// No task holds it: the next task can carry it on, counting its spend from here.
    Free(SessionSpend),
    /// A task on it waits on its question, or its agent runs: that task's next run counts
    /// from where its own record stands, so a second task in between would be counted twice.
    HeldByATask,
    /// A task that was to resume it found it gone.
    Gone,
}

impl SessionNow {
    /// The session's standing: gone when any task found it so, held while a task on it is not
    /// over, else free at the spend of the task that ran on it last.
    ///
    /// The spend is the last task's and not the finished task's own, because a task that
    /// carried it on and was then stopped, failed or undone spent on the session too: counted
    /// from the finished task's figure, that spend would be charged again to the next task and
    /// taken out of its fresh cap. Since only the latest task asked in the instruction's own
    /// file is carried on (R4), `carried_on` refuses that case first, and the finished task is
    /// always the last on its session; reading the last task's spend costs nothing and stays
    /// right should that ever change.
    ///
    /// Example: a task ended `done` with the session at $1.71; a task that carried it on was
    /// stopped with the session at $2.01; the next task to carry it on counts from $2.01.
    fn of(tasks: &[TaskRecord], finished: &TaskRecord) -> SessionNow {
        let on_it: Vec<&TaskRecord> = tasks
            .iter()
            .filter(|task| task.session_id == finished.session_id)
            .collect();
        if on_it
            .iter()
            .any(|task| task.note.as_deref() == Some(SESSION_GONE_NOTE))
        {
            return SessionNow::Gone;
        }
        if on_it.iter().any(|task| !task.state.is_over()) {
            return SessionNow::HeldByATask;
        }
        let last = on_it
            .iter()
            .max_by_key(|task| task.ended.unwrap_or(task.started))
            .map_or(finished.session_spend, |task| task.session_spend);
        SessionNow::Free(last)
    }
}

/// The steps of [`start_task`], for a task on its own session or on an earlier task's.
fn begin_task(
    order: &TaskOrder,
    beginning: Beginning,
    way_back: WayBack,
    deps: &TaskDeps,
    before_the_agent: impl FnOnce(&Arc<LiveTask>),
) -> Result<StartedTask, TaskRefused> {
    refuse_a_spent_day(deps)?;
    if !deps.fences.allows(&deps.root.join(&order.file)) {
        return Err(TaskRefused::Fenced(order.file.clone()));
    }
    let now = deps.clock.now();
    let record = beginning.record(order, now);
    let live = Arc::new(LiveTask::new(record.clone()));
    let _ = deps.tasks.append(&record);
    let _ = deps
        .journal
        .write(&live.id, "instruction", &order.instruction);
    let request = TaskRequest {
        task: live.id.clone(),
        prompt: task_prompt(&place_of(order, deps)),
        system: agent_rules(deps.editor.writes_land()),
        model: deps.config.model.clone(),
        budget_usd: deps.config.budget_per_task,
        max_turns: deps.config.max_turns,
        root: deps.root.clone(),
        way_back,
        session: beginning.session(),
    };
    before_the_agent(&live);
    match deps.agent.start(&request) {
        Ok(running) => Ok(StartedTask { live, running }),
        Err(why) => {
            let failed = live.update(|record| {
                record.state = TaskState::Failed;
                record.ended = Some(now);
                record.note = Some(why.to_string());
            });
            let _ = deps.tasks.append(&failed);
            Err(TaskRefused::NotStarted(why.to_string()))
        }
    }
}

/// Refuses when the day's cap is spent (or the ledger cannot be read).
pub(super) fn refuse_a_spent_day(deps: &TaskDeps) -> Result<(), TaskRefused> {
    let errands = deps
        .ledger
        .read()
        .map_err(|e| TaskRefused::NotStarted(e.to_string()))?
        .errands;
    let spent = spent_today(&errands, deps.clock.now(), deps.clock.offset());
    if day_allows(spent, &deps.config) {
        Ok(())
    } else {
        Err(TaskRefused::DaySpent {
            spent,
            cap: deps.config.budget_per_day,
        })
    }
}

fn place_of(order: &TaskOrder, deps: &TaskDeps) -> TaskPlace {
    let file = std::path::Path::new(&order.file);
    TaskPlace {
        instruction: order.instruction.clone(),
        file: order.file.clone(),
        line: order.line,
        unit: deps.context.unit_at(file, &order.text, order.line),
        notes: deps.context.notes_near(file, &order.text, order.line),
        rules: deps.context.rules(),
        unsaved: unsaved_edits_text(&sendable(&order.unsaved, deps)),
        generated_regions: generated_regions_line([order.text.as_str()]),
    }
}

/// The unsaved edits a model may be sent: none in a fenced file.
fn sendable(unsaved: &[FileEdit], deps: &TaskDeps) -> Vec<FileEdit> {
    unsaved
        .iter()
        .filter(|edit| deps.fences.allows(&deps.root.join(&edit.path)))
        .cloned()
        .collect()
}
