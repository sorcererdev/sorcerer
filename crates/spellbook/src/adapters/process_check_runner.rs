//! A check as a process: started in a group of its own (`platform::process::start`), its output
//! read as it comes, and the whole group stopped at the timeout, when the check ends (a program
//! it left behind is not left running), and when the editor's server stops
//! ([`RunningChecks::stop_all`]).

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, Weak, mpsc};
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
#[derive(Default)]
pub struct ProcessCheckRunner {
    /// The checks running now, so the editor's server can stop them when it stops.
    pub running: RunningChecks,
}

/// The checks running now, shared between the threads that run them and whoever may need to
/// stop them all (the editor's server, when the editor quits mid-check).
#[derive(Debug, Clone, Default)]
pub struct RunningChecks(Arc<Mutex<Vec<Weak<Mutex<Running>>>>>);

impl RunningChecks {
    /// Stops every check still running, with everything it started, and waits until they are
    /// gone. Each check then ends as stopped.
    pub fn stop_all(&self) {
        let running: Vec<Arc<Mutex<Running>>> =
            self.listed().iter().filter_map(Weak::upgrade).collect();
        for check in running {
            lock(&check).stop_group();
        }
    }

    /// Lists a check, forgetting those that have ended.
    fn add(&self, check: &Arc<Mutex<Running>>) {
        let mut listed = self.listed();
        listed.retain(|weak| weak.strong_count() > 0);
        listed.push(Arc::downgrade(check));
    }

    fn listed(&self) -> std::sync::MutexGuard<'_, Vec<Weak<Mutex<Running>>>> {
        lock(&self.0)
    }
}

/// A lock that a thread which panicked while holding it does not poison.
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl CheckRunner for ProcessCheckRunner {
    /// Story: start the command with its output piped, and list it as running; read both
    /// streams into the last lines; wait for it, stopping the group at the timeout; stop what
    /// it left behind; the result is its exit, or a failure.
    fn run(&self, args: &[String], dir: &Path, timeout: Duration) -> CheckRan {
        let mut started = match start(command_of(args, dir)) {
            Ok(running) => running,
            Err(e) => return could_not_start(args, &e),
        };
        let tail = LastLines::default();
        let readers = read_output(&mut started, &tail);
        let running = Arc::new(Mutex::new(started));
        self.running.add(&running);
        let ended = wait_or_stop(&running, timeout);
        lock(&running).stop_group();
        readers.wait(OUTPUT_GRACE);
        CheckRan {
            result: ended.result(),
            output_tail: last_of(
                tail.lines()
                    .into_iter()
                    .chain(ended_text(&ended, timeout))
                    .collect(),
            ),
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
    Exited {
        success: bool,
    },
    TimedOut,
    /// The system could not say whether it is still running; it was stopped.
    Lost(String),
}

impl Ended {
    /// Only an exit with success passes.
    fn result(&self) -> CheckResult {
        match self {
            Ended::Exited { success: true } => CheckResult::Passed,
            Ended::Exited { success: false } | Ended::TimedOut | Ended::Lost(_) => {
                CheckResult::Failed
            }
        }
    }
}

/// Waits for the process, and stops it with everything it started once `timeout` has passed.
fn wait_or_stop(running: &Mutex<Running>, timeout: Duration) -> Ended {
    let started = Instant::now();
    loop {
        let now = lock(running).try_wait();
        match now {
            Ok(Some(status)) => {
                return Ended::Exited {
                    success: status.success(),
                };
            }
            Ok(None) if started.elapsed() < timeout => std::thread::sleep(POLL),
            Ok(None) => {
                lock(running).stop();
                return Ended::TimedOut;
            }
            Err(e) => {
                lock(running).stop();
                return Ended::Lost(e.to_string());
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

/// The line after the output that says how the check ended, when its exit does not:
/// `stopped after 600 s`, or `stopped: the system lost track of it (…)`.
fn ended_text(ended: &Ended, timeout: Duration) -> Option<String> {
    match ended {
        Ended::Exited { .. } => None,
        Ended::TimedOut => Some(format!("stopped after {} s", timeout.as_secs())),
        Ended::Lost(why) => Some(format!("stopped: the system lost track of it ({why})")),
    }
}

fn could_not_start(args: &[String], e: &std::io::Error) -> CheckRan {
    CheckRan {
        result: CheckResult::Failed,
        output_tail: vec![format!("could not start {}: {e}", args[0])],
    }
}
