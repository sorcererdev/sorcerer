//! `lackey answer <task> "text"`: the person's answer to a task waiting on its question, from
//! the terminal. The task's session runs again with the answer; its changes are written to the
//! disk and what it says is printed when it ends, as for `lackey FILE:LINE`.

use std::io::Write;

use anyhow::Result;
use sorcerer_core::domain::project::Project;
use sorcerer_core::ports::env::Env;

use crate::domain::task::{TaskRecord, TaskState};
use crate::usecases::run_task::{ANSWER_NOT_TAKEN_NOTE, ResumeOrder, SESSION_GONE_NOTE};

use super::run::{print_what_it_said, terminal_runner};
use super::run_cli::Wiring;

/// Resumes the task with the answer and prints what it said. Exit 0 when it finished (or
/// parked on another question), 1 when it failed, stopped or was refused, or when the agent
/// never took the answer (its session is gone, or it ended before it began), 2 when it could
/// not run.
///
/// The terminal holds no texts the task last saw, so the agent is told its files may have
/// changed and to read before it writes.
pub(super) fn answer_here(
    task: &str,
    answer: &str,
    project: Project,
    env: &dyn Env,
    wiring: &Wiring,
    out: &mut dyn Write,
) -> Result<i32> {
    let (editor, runner) = terminal_runner(&project, env, wiring)?;
    let order = ResumeOrder {
        task: task.to_string(),
        answer: answer.to_string(),
        edits_since: None,
    };
    let ended = runner.answer(&order);
    print_what_it_said(&editor, out)?;
    Ok(match ended {
        Ok(record) if the_answer_was_taken(&record) => 0,
        Ok(_) => 1,
        Err(refused) => {
            writeln!(out, "{}", refused.text())?;
            1
        }
    })
}

/// Whether the run the answer started ended well: the task is done, or waits on another
/// question, and its note does not say the agent never took the answer.
fn the_answer_was_taken(record: &TaskRecord) -> bool {
    let never_taken = record
        .note
        .as_deref()
        .is_some_and(|note| note == SESSION_GONE_NOTE || note.starts_with(ANSWER_NOT_TAKEN_NOTE));
    matches!(record.state, TaskState::Done | TaskState::Waiting) && !never_taken
}
