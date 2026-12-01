//! A check as a process: started in a group of its own (`platform::process::start`), its output
//! read as it comes, and the whole group stopped at the timeout.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use sorcerer_core::adapters::platform::process::{Running, start};

use crate::domain::aggregate_record::CheckResult;
use crate::ports::check_runner::{CheckRan, CheckRunner};

/// How many of the last lines a check's reply keeps.
pub const OUTPUT_TAIL_LINES: usize = 40;

/// How often a running check is looked at.
const POLL: Duration = Duration::from_millis(50);

/// How long the output is waited for once the check has ended: a program it left running may
/// hold the pipe open.
const OUTPUT_GRACE: Duration = Duration::from_secs(2);

/// Runs checks as processes on this machine.
pub struct ProcessCheckRunner;

impl CheckRunner for ProcessCheckRunner {
    /// Story: start the command with its output piped; read both streams into the last lines;
    /// wait for it, stopping the group at the timeout; the result is its exit, or a failure.
    fn run(&self, args: &[String], dir: &Path, timeout: Duration) -> CheckRan {
        let mut running = match start(command_of(args, dir)) {
            Ok(running) => running,
            Err(e) => return could_not_start(args, &e),
        };
        let tail = LastLines::default();
        let readers = read_output(&mut running, &tail);
        let ended = wait_or_stop(&mut running, timeout);
        readers.wait(OUTPUT_GRACE);
        let mut lines = tail.lines();
        let result = match ended {
            Ended::Exited { success: true } => CheckResult::Passed,
            Ended::Exited { success: false } => CheckResult::Failed,
            Ended::TimedOut => {
                lines.push(stopped_text(timeout));
                CheckResult::Failed
            }
        };
        CheckRan {
            result,
            output_tail: last_of(lines),
        }
    }
}

fn command_of(args: &[String], dir: &Path) -> Command {
    let mut command = Command::new(&args[0]);
    command
        .args(&args[1..])
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// How the check's process ended.
enum Ended {
    Exited { success: bool },
    TimedOut,
}

/// Waits for the process, and stops it with everything it started once `timeout` has passed.
fn wait_or_stop(running: &mut Running, timeout: Duration) -> Ended {
    let started = Instant::now();
    loop {
        match running.try_wait() {
            Ok(Some(status)) => {
                return Ended::Exited {
                    success: status.success(),
                };
            }
            Ok(None) if started.elapsed() < timeout => std::thread::sleep(POLL),
            Ok(None) | Err(_) => {
                running.stop();
                return Ended::TimedOut;
            }
        }
    }
}

/// The last lines printed, from both streams, shared with the threads that read them.
#[derive(Clone, Default)]
struct LastLines(Arc<Mutex<VecDeque<String>>>);

impl LastLines {
    fn push(&self, line: String) {
        let mut lines = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        lines.push_back(line);
        if lines.len() > OUTPUT_TAIL_LINES {
            lines.pop_front();
        }
    }

    fn lines(&self) -> Vec<String> {
        let lines = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        lines.iter().cloned().collect()
    }
}

/// The threads reading the output; each says when its stream closed.
struct Readers {
    done: mpsc::Receiver<()>,
    count: usize,
}

impl Readers {
    /// Waits until every stream closed, at most `grace` in all.
    fn wait(&self, grace: Duration) {
        let until = Instant::now() + grace;
        for _ in 0..self.count {
            let left = until.saturating_duration_since(Instant::now());
            if self.done.recv_timeout(left).is_err() {
                return;
            }
        }
    }
}

fn read_output(running: &mut Running, tail: &LastLines) -> Readers {
    let (sender, done) = mpsc::channel();
    let streams: Vec<Box<dyn Read + Send>> = [
        running
            .take_stdout()
            .map(|out| Box::new(out) as Box<dyn Read + Send>),
        running
            .take_stderr()
            .map(|err| Box::new(err) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    .collect();
    let count = streams.len();
    for stream in streams {
        let tail = tail.clone();
        let sender = sender.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                tail.push(line.trim_end_matches('\r').to_string());
            }
            let _ = sender.send(());
        });
    }
    Readers { done, count }
}

/// The last [`OUTPUT_TAIL_LINES`] lines.
fn last_of(lines: Vec<String>) -> Vec<String> {
    let skip = lines.len().saturating_sub(OUTPUT_TAIL_LINES);
    lines.into_iter().skip(skip).collect()
}

// The runner's text.

/// `stopped after 600 s`.
fn stopped_text(timeout: Duration) -> String {
    format!("stopped after {} s", timeout.as_secs())
}

fn could_not_start(args: &[String], e: &std::io::Error) -> CheckRan {
    CheckRan {
        result: CheckResult::Failed,
        output_tail: vec![format!("could not start {}: {e}", args[0])],
    }
}
