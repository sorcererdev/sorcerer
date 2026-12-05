//! An agent that plays a script: events it reports, and calls it makes back to the server
//! through the real loopback port (as its MCP server and hooks would), recording each reply.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError};
use lackey::adapters::loopback::ask_loopback;
use lackey::domain::agent_event::{AgentEvent, Finished};
use lackey::domain::loopback_message::{LoopbackReply, LoopbackRequest, RequestBody};
use lackey::domain::seen_files::FileRead;
use lackey::domain::session_spend::CostReported;
use lackey::ports::agent::{Agent, NextEvent, Running, TaskRequest};
use serde_json::{Value, json};

/// One step of the script.
#[derive(Clone)]
pub enum Step {
    Event(AgentEvent),
    /// A medium tool's call, by name without the prefix.
    Tool(&'static str, Value),
    /// The hook after a tool call.
    Hook,
    /// A `Read` of a file (relative to the root) on the disk, and the hook after it, which says
    /// which lines it showed, as claude's does: from `start_line`, `limit` lines (to the end
    /// when `None`).
    Read {
        path: String,
        start_line: u64,
        limit: Option<u64>,
    },
    /// A permission question about a command.
    Bash(&'static str),
    /// A request with this body, as a helper process would send it.
    Request(RequestBody),
    /// Waits for the step's milliseconds.
    Sleep(u64),
    /// Runs this, as a test moves a clock.
    Do(Arc<dyn Fn() + Send + Sync>),
    /// The end of the turn, at this cost.
    Finish(f64),
    /// Runs until stopped.
    Hang,
}

pub fn tool_use(name: &str, input: Value) -> Step {
    Step::Event(AgentEvent::ToolUse {
        name: name.to_string(),
        input,
        parent: None,
    })
}

/// A `Read` of the whole of a file.
pub fn read_whole(path: &str) -> Step {
    Step::Read {
        path: path.to_string(),
        start_line: 1,
        limit: None,
    }
}

/// What claude's hook reports of a `Read` of the file on the disk: `limit` lines from `start`
/// (from 1), with their line endings, and how many the file has. The path is made absolute, as
/// claude reports it.
fn read_on_disk(root: &std::path::Path, path: &str, start: u64, limit: Option<u64>) -> FileRead {
    let full = root.join(path);
    let text = std::fs::read_to_string(&full).unwrap_or_default();
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let shown: Vec<&str> = lines
        .iter()
        .skip(start.saturating_sub(1) as usize)
        .take(limit.map_or(usize::MAX, |limit| limit as usize))
        .copied()
        .collect();
    FileRead {
        path: full.to_string_lossy().into_owned(),
        start_line: start,
        lines_shown: shown.len() as u64,
        total_lines: lines.len() as u64,
        // as claude 2.1.332's `Read` shows a file: CRLF as LF, no byte-order mark
        text: shown
            .concat()
            .replace("\r\n", "\n")
            .trim_start_matches('\u{feff}')
            .to_string(),
        cut: false,
    }
}

#[derive(Default)]
pub struct ScriptedAgent {
    pub script: Mutex<Vec<Step>>,
    /// The scripts of the runs after the first (a resumed task's), in order.
    pub later_runs: Mutex<VecDeque<Vec<Step>>>,
    /// The replies to each call, in order.
    pub replies: Arc<Mutex<Vec<LoopbackReply>>>,
    pub requests: Mutex<Vec<TaskRequest>>,
    /// Whether `start` fails.
    pub fails: bool,
    /// Whether the script plays before `start` returns, as an agent that calls back at once
    /// can on a loaded machine.
    pub plays_before_start_returns: bool,
}

impl ScriptedAgent {
    pub fn playing(script: Vec<Step>) -> ScriptedAgent {
        ScriptedAgent {
            script: Mutex::new(script),
            ..ScriptedAgent::default()
        }
    }

    /// The agent plays `script` on its next run after the ones already given.
    pub fn then(self, script: Vec<Step>) -> ScriptedAgent {
        self.later_runs.lock().unwrap().push_back(script);
        self
    }

    pub fn replies(&self) -> Vec<LoopbackReply> {
        self.replies.lock().unwrap().clone()
    }
}

impl Agent for ScriptedAgent {
    fn start(&self, request: &TaskRequest) -> sorcerer_core::Result<Box<dyn Running>> {
        if self.fails {
            return Err(sorcerer_core::Error::Config {
                file: "claude".into(),
                why: "no claude".into(),
            });
        }
        self.requests.lock().unwrap().push(request.clone());
        let next = self
            .later_runs
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_default();
        let script = std::mem::replace(&mut *self.script.lock().unwrap(), next);
        let (sender, events) = crossbeam_channel::unbounded();
        let stopped = Arc::new(AtomicBool::new(false));
        let (request, replies, stop) = (request.clone(), self.replies.clone(), stopped.clone());
        let play = move || {
            let call = |body: RequestBody| {
                let asked = LoopbackRequest {
                    token: request.way_back.token.clone(),
                    task: request.task.clone(),
                    body,
                };
                let reply = ask_loopback(request.way_back.port, &asked).unwrap();
                replies.lock().unwrap().push(reply);
            };
            for step in script {
                match step {
                    Step::Event(event) => {
                        let _ = sender.send(event);
                    }
                    Step::Tool(name, arguments) => call(RequestBody::Tool {
                        name: name.to_string(),
                        arguments,
                    }),
                    Step::Hook => call(RequestBody::Edits {
                        event: "post-tool-use".into(),
                        read: None,
                    }),
                    Step::Read {
                        path,
                        start_line,
                        limit,
                    } => call(RequestBody::Edits {
                        event: "post-tool-use".into(),
                        read: Some(read_on_disk(&request.root, &path, start_line, limit)),
                    }),
                    Step::Bash(command) => call(RequestBody::Permission {
                        tool: "Bash".into(),
                        input: json!({ "command": command }),
                    }),
                    Step::Request(body) => call(body),
                    Step::Sleep(ms) => std::thread::sleep(Duration::from_millis(ms)),
                    Step::Do(run) => run(),
                    Step::Finish(cost) => {
                        let _ = sender.send(AgentEvent::Finished(Finished {
                            cost: Some(CostReported::WholeSession(cost)),
                            session_id: Some("s1".into()),
                            is_error: false,
                            text: "done".into(),
                            turns: 3,
                        }));
                    }
                    Step::Hang => {
                        while !stop.load(Ordering::SeqCst) {
                            std::thread::sleep(Duration::from_millis(10));
                        }
                    }
                }
            }
        };
        if self.plays_before_start_returns {
            play();
        } else {
            std::thread::spawn(play);
        }
        Ok(Box::new(ScriptedRunning { events, stopped }))
    }
}

struct ScriptedRunning {
    events: Receiver<AgentEvent>,
    stopped: Arc<AtomicBool>,
}

impl Running for ScriptedRunning {
    fn next_event(&mut self, wait: Duration) -> NextEvent {
        match self.events.recv_timeout(wait) {
            Ok(event) => NextEvent::Event(event),
            Err(RecvTimeoutError::Timeout) => NextEvent::Waiting,
            Err(RecvTimeoutError::Disconnected) => NextEvent::Ended,
        }
    }

    fn close_input(&mut self) {}

    fn stop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
    }
}
