//! The agent seam: what runs a task. The live one is Claude Code headless (`claude -p` with
//! stream-json in and out); a second adapter (another harness) can come without touching the
//! use cases.

use std::path::PathBuf;
use std::time::Duration;

use sorcerer_core::Result;

use crate::domain::agent_event::AgentEvent;

/// How the agent's helper processes reach the server that runs the task: its loopback port
/// and token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WayBack {
    pub port: u16,
    pub token: String,
}

/// One task for the agent to run.
#[derive(Debug, Clone)]
pub struct TaskRequest {
    /// The task's id, which its helper processes name in every request.
    pub task: String,
    /// The first message: the task (`task_prompt`).
    pub prompt: String,
    /// What is appended to the agent's own system prompt: the editor's rules.
    pub system: String,
    /// The model alias (`sonnet`).
    pub model: String,
    /// The most the task may spend, in dollars.
    pub budget_usd: f64,
    pub max_turns: u32,
    /// The project root, where the agent runs.
    pub root: PathBuf,
    pub way_back: WayBack,
    /// A new conversation, or one carried on.
    pub session: Session,
}

/// Which conversation a task's run is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Session {
    /// A conversation of its own, started by this run.
    New,
    /// The conversation an earlier run of the task left, by its session id: the agent sees
    /// what was said and done in it. It grants nothing: every permission is given again.
    Resumed(SessionId),
}

/// A session's id, checked so that it can stand on a command line as one argument's value.
///
/// The id is read back from `tasks.jsonl`, a file other programs can write, and it is passed
/// to the agent after `--resume`. A text that began with `-` there would be read as a flag of
/// its own (one that lifts the fences, say). So an id is 1 to 128 letters, digits, `-` or `_`,
/// and starts with a letter or a digit.
///
/// Example: `f5933d9e-2b1c-4c0a-9d3e-1a2b3c4d5e6f` is an id; `--settings`, `a b` and the empty
/// text are not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionId(String);

impl SessionId {
    /// The id, when `text` is one; `None` for anything that could be read as something else.
    pub fn parse(text: &str) -> Option<SessionId> {
        let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        let starts_plainly = text.starts_with(|c: char| c.is_ascii_alphanumeric());
        (starts_plainly && text.len() <= 128 && text.chars().all(plain))
            .then(|| SessionId(text.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What the next look at a running agent found.
#[derive(Debug, Clone, PartialEq)]
pub enum NextEvent {
    Event(AgentEvent),
    /// Nothing within the wait; it still runs.
    Waiting,
    /// It ended (its output closed).
    Ended,
}

/// Starts tasks.
pub trait Agent: Send + Sync {
    /// Starts the agent on the task; it begins at once with the request's prompt.
    fn start(&self, request: &TaskRequest) -> Result<Box<dyn Running>>;
}

/// A running agent.
pub trait Running: Send {
    /// The next thing it did, waiting at most `wait`.
    fn next_event(&mut self, wait: Duration) -> NextEvent;
    /// Says there is nothing more to send: it ends once its turn is over.
    fn close_input(&mut self);
    /// Stops it and everything it started.
    fn stop(&mut self);
    /// What it wrote on its error output, once it has ended; empty when it wrote nothing (or
    /// the agent keeps none). It is why a run ended with no result, in the agent's own words.
    fn error_output(&mut self) -> String {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_id_is_plain_and_never_reads_as_a_flag() {
        for id in [
            "f5933d9e-2b1c-4c0a-9d3e-1a2b3c4d5e6f",
            "s1",
            "fake_session-2",
        ] {
            assert_eq!(SessionId::parse(id).unwrap().as_str(), id);
        }
        let long = "a".repeat(129);
        for not_an_id in [
            "",
            "-",
            "--settings",
            "-s1",
            "a b",
            "a\nb",
            "a=b",
            "é1",
            &long,
        ] {
            assert_eq!(SessionId::parse(not_an_id), None, "{not_an_id}");
        }
    }
}
