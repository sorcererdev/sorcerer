//! Running tasks with their way back: the loopback port open, each live task findable by its
//! id, so a helper process's request reaches the task it names.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::domain::loopback_message::LoopbackReply;
use crate::domain::task::TaskRecord;
use crate::usecases::run_task::{
    LiveTask, ResumeOrder, ResumeRefused, StartedTask, TaskDeps, TaskOrder, TaskRefused,
    answer_request, continue_task, follow_task, resume_task, start_task,
};

use super::loopback::{Handler, Loopback};

/// The tasks a server (or one command) runs, and the port their helpers call back on.
pub struct TaskRunner {
    deps: TaskDeps,
    live: Arc<Mutex<HashMap<String, Arc<LiveTask>>>>,
    loopback: Loopback,
}

impl TaskRunner {
    /// Opens the loopback port; each request is answered for the live task it names.
    pub fn open(deps: TaskDeps) -> std::io::Result<TaskRunner> {
        let live: Arc<Mutex<HashMap<String, Arc<LiveTask>>>> = Arc::default();
        let (known, answering) = (live.clone(), deps.clone());
        let handler: Handler = Arc::new(move |request| {
            let task = lock(&known).get(&request.task).cloned();
            match task {
                Some(task) => answer_request(&task, &request.body, &answering),
                None => LoopbackReply::error(format!("no task {}", request.task)),
            }
        });
        Ok(TaskRunner {
            deps,
            live,
            loopback: Loopback::open(handler)?,
        })
    }

    /// Starts a task, findable by its helpers before its agent starts: the agent's first call
    /// back may come before `start` returns.
    pub fn start(&self, order: &TaskOrder) -> Result<StartedTask, TaskRefused> {
        self.start_with(order, |_| {})
    }

    /// [`TaskRunner::start`], and `before_the_agent` gets the task once it is findable and
    /// before the agent starts, for what else the agent's calls need in place (the editor's
    /// first look, the task its view reads).
    pub fn start_with(
        &self,
        order: &TaskOrder,
        before_the_agent: impl FnOnce(&Arc<LiveTask>),
    ) -> Result<StartedTask, TaskRefused> {
        self.findable_while_starting(before_the_agent, |findable| {
            start_task(order, self.loopback.way_back(), &self.deps, findable)
        })
    }

    /// Starts a task that carries on the finished task `earlier`, on its session, as
    /// [`TaskRunner::start_with`] starts one.
    pub fn continue_with(
        &self,
        order: &TaskOrder,
        earlier: &str,
        before_the_agent: impl FnOnce(&Arc<LiveTask>),
    ) -> Result<StartedTask, TaskRefused> {
        self.findable_while_starting(before_the_agent, |findable| {
            continue_task(
                order,
                earlier,
                self.loopback.way_back(),
                &self.deps,
                findable,
            )
        })
    }

    /// Resumes a waiting task with the person's answer, findable by its helpers before its
    /// agent starts, as [`TaskRunner::start`] does.
    pub fn resume(&self, order: &ResumeOrder) -> Result<StartedTask, ResumeRefused> {
        self.resume_with(order, |_| {})
    }

    /// [`TaskRunner::resume`], with `before_the_agent` as in [`TaskRunner::start_with`].
    pub fn resume_with(
        &self,
        order: &ResumeOrder,
        before_the_agent: impl FnOnce(&Arc<LiveTask>),
    ) -> Result<StartedTask, ResumeRefused> {
        self.findable_while_starting(before_the_agent, |findable| {
            resume_task(order, self.loopback.way_back(), &self.deps, findable)
        })
    }

    /// Resumes and follows a waiting task.
    pub fn answer(&self, order: &ResumeOrder) -> Result<TaskRecord, ResumeRefused> {
        let started = self.resume(order)?;
        Ok(self.follow(started))
    }

    /// Runs `start` (a start or a resume), which hands the live task over before its agent
    /// starts: the task is made findable then. An agent that did not start leaves no live
    /// task, so the next one does not see it running.
    fn findable_while_starting<Refused>(
        &self,
        before_the_agent: impl FnOnce(&Arc<LiveTask>),
        start: impl FnOnce(&mut dyn FnMut(&Arc<LiveTask>)) -> Result<StartedTask, Refused>,
    ) -> Result<StartedTask, Refused> {
        let mut findable: Option<String> = None;
        let mut before_the_agent = Some(before_the_agent);
        let started = start(&mut |live| {
            lock(&self.live).insert(live.id.clone(), live.clone());
            findable = Some(live.id.clone());
            if let Some(before_the_agent) = before_the_agent.take() {
                before_the_agent(live);
            }
        });
        if started.is_err()
            && let Some(id) = findable
        {
            lock(&self.live).remove(&id);
        }
        started
    }

    /// Follows a started task to its end (on the calling thread) and forgets it.
    pub fn follow(&self, started: StartedTask) -> TaskRecord {
        let id = started.live.id.clone();
        let record = follow_task(started, &self.deps);
        lock(&self.live).remove(&id);
        record
    }

    /// Starts and follows a task.
    pub fn run(&self, order: &TaskOrder) -> Result<TaskRecord, TaskRefused> {
        let started = self.start(order)?;
        Ok(self.follow(started))
    }

    /// A live task by its id.
    pub fn live(&self, id: &str) -> Option<Arc<LiveTask>> {
        lock(&self.live).get(id).cloned()
    }

    /// Every live task.
    pub fn all_live(&self) -> Vec<Arc<LiveTask>> {
        lock(&self.live).values().cloned().collect()
    }

    pub fn deps(&self) -> &TaskDeps {
        &self.deps
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
