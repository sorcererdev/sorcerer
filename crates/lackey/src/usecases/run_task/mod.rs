//! Running one task: start it, follow it, answer its helper processes, finish it.
//!
//! - `start.rs`: `start_task` (the day's cap, the record, the first message, the agent), and
//!   `continue_task`, the same on a finished task's session with a cap of its own.
//! - `follow.rs`: `follow_task` (the status line, the final text, the end).
//! - `answer_request.rs`: `answer_request`, which routes a helper's request to
//!   `tool_calls.rs` (`answer_tool_call`, the seven mediums), `permissions.rs`
//!   (`answer_permission`, Bash asked once) or `feed.rs` (`edits_for_agent`, the hook).
//! - `finish.rs`: `finish_task` (the record, the ledger, the done message).
//! - `resume.rs`: `resume_task` (a waiting task's answer starts its session again).
//! - `task_deps.rs`: `TaskDeps` and `LiveTask`, what a task's threads share.

mod answer_request;
mod feed;
mod finish;
mod follow;
mod permissions;
mod resume;
mod showing;
mod start;
mod task_deps;
mod tool_calls;

pub use answer_request::answer_request;
pub use feed::STOP_EVENT;
pub use finish::{
    ANSWER_NOT_TAKEN_NOTE, Ending, NOT_CONTINUED_NOTE, NotContinued, SESSION_GONE_NOTE, TASK_VERB,
    finish_task,
};
pub use follow::follow_task;
pub use resume::{ResumeOrder, ResumeRefused, resume_task};
pub use start::{StartedTask, TaskOrder, TaskRefused, continue_task, start_task};
pub use task_deps::{LiveTask, TaskDeps};
