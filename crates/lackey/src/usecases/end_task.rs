//! A finished task's end: the person kept it (saved every file it changed) or took it back.

use crate::domain::task::{FilesSettled, TaskRecord, TaskState};
use crate::ports::clock::Clock;
use crate::ports::task_store::TaskStore;

/// Records the task's last state and gives the record back.
pub fn record_task_end(
    task: &TaskRecord,
    state: TaskState,
    tasks: &dyn TaskStore,
    clock: &dyn Clock,
) -> TaskRecord {
    let ended = TaskRecord {
        state,
        ended: task.ended.or(Some(clock.now())),
        ..task.clone()
    };
    let _ = tasks.append(&ended);
    ended
}

/// Records that the person saved, or took back, every file the task changed, on the task's
/// latest record, and gives that record back.
///
/// The latest record, not the one the caller holds: the editor holds a task as it was when its
/// run ended, and since then it may have been parked on its question or resumed. A task that is
/// over ends `kept` or `undone`; one that is not (it waits on its question, or runs again)
/// keeps its state and its question (`TaskRecord::with_files_settled`).
///
/// Example: a task the editor shows `done` that has since been parked `waiting`; its last file
/// is saved, and the line written is `waiting`, its question kept, `files_settled: kept`.
pub fn record_files_settled(
    task: &TaskRecord,
    settled: FilesSettled,
    tasks: &dyn TaskStore,
    clock: &dyn Clock,
) -> TaskRecord {
    let latest = tasks
        .read()
        .ok()
        .and_then(|rows| rows.tasks.into_iter().find(|known| known.id == task.id))
        .unwrap_or_else(|| task.clone());
    let settled = latest.with_files_settled(settled, clock.now());
    let _ = tasks.append(&settled);
    settled
}
