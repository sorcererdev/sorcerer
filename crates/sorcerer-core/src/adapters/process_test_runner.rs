//! A test run as a process: started in a group of its own (`platform::process::start`), both
//! pipes read on threads and handed over line by line as they arrive, and the whole group
//! stopped when the run ends, is stopped, or passes its timeout (a program the runner left
//! behind, such as a database a test started, is not left running).
//!
//! Unlike a step's check, nothing is cut: every line is handed over.

use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::adapters::platform::process::{Running, start};
use crate::domain::project_tests::test_run::{ProcessEnded, Stream};
use crate::ports::test_runner::{StopFlag, TestRunner};

/// How often the process and the stop flag are looked at while no line arrives.
const POLL: Duration = Duration::from_millis(50);

/// How long the pipes are read once the group has been stopped: a pipe a stopped program held
/// closes at once, so this is only for a system slow to say so.
const OUTPUT_GRACE: Duration = Duration::from_secs(2);

/// Runs tests as processes on this machine.
#[derive(Debug, Default, Clone, Copy)]
pub struct ProcessTestRunner;

impl TestRunner for ProcessTestRunner {
    /// Story: start the command with both pipes read on threads; hand over each line as it
    /// arrives while waiting for the process, the stop flag or the timeout; stop the group;
    /// hand over what is left in the pipes.
    fn run(
        &self,
        args: &[String],
        dir: &Path,
        timeout: Option<Duration>,
        stop: &StopFlag,
        each_line: &mut dyn FnMut(&str, Stream),
    ) -> ProcessEnded {
        if args.is_empty() {
            return ProcessEnded::CouldNotStart(NO_PROGRAM.to_string());
        }
        let mut running = match start(command_of(args, dir)) {
            Ok(running) => running,
            Err(e) => return ProcessEnded::CouldNotStart(could_not_start_text(args, &e)),
        };
        let mut lines = read_lines(&mut running);
        let ended = wait_handing_over(&mut running, &mut lines, timeout, stop, each_line);
        running.stop_group();
        lines.hand_over_the_rest(each_line);
        ended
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

/// The lines the reading threads send, and how many streams are still open.
struct Lines {
    received: mpsc::Receiver<Option<(String, Stream)>>,
    open_streams: usize,
}

impl Lines {
    /// Hands over the next line when one arrives within `wait`. A stream that closes sends
    /// `None`, which is counted, not handed over.
    fn hand_over_next(&mut self, wait: Duration, each_line: &mut dyn FnMut(&str, Stream)) {
        match self.received.recv_timeout(wait) {
            Ok(Some((line, stream))) => each_line(&line, stream),
            Ok(None) => self.open_streams = self.open_streams.saturating_sub(1),
            Err(_) => {}
        }
    }

    /// Hands over every line left, until both streams have closed. When nothing arrives for
    /// [`OUTPUT_GRACE`] while one is still open, it says so in a last line rather than cut
    /// silently.
    fn hand_over_the_rest(mut self, each_line: &mut dyn FnMut(&str, Stream)) {
        while self.open_streams > 0 {
            match self.received.recv_timeout(OUTPUT_GRACE) {
                Ok(Some((line, stream))) => each_line(&line, stream),
                Ok(None) => self.open_streams -= 1,
                Err(_) => return each_line(OUTPUT_NOT_ALL_READ, Stream::Out),
            }
        }
        while let Ok(Some((line, stream))) = self.received.try_recv() {
            each_line(&line, stream);
        }
    }
}

/// Starts a thread on each pipe that sends its lines, then `None` when it closes.
fn read_lines(running: &mut Running) -> Lines {
    let (sender, received) = mpsc::channel();
    let streams: Vec<(Box<dyn Read + Send>, Stream)> = [
        running
            .take_stdout()
            .map(|out| (Box::new(out) as Box<dyn Read + Send>, Stream::Out)),
        running
            .take_stderr()
            .map(|err| (Box::new(err) as Box<dyn Read + Send>, Stream::Err)),
    ]
    .into_iter()
    .flatten()
    .collect();
    let open_streams = streams.len();
    for (pipe, stream) in streams {
        let sender = sender.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(pipe).split(b'\n').map_while(Result::ok) {
                let text = String::from_utf8_lossy(&line)
                    .trim_end_matches('\r')
                    .to_string();
                let _ = sender.send(Some((text, stream)));
            }
            let _ = sender.send(None);
        });
    }
    Lines {
        received,
        open_streams,
    }
}

/// Hands over lines until the process exits, the flag is raised or the timeout passes.
fn wait_handing_over(
    running: &mut Running,
    lines: &mut Lines,
    timeout: Option<Duration>,
    stop: &StopFlag,
    each_line: &mut dyn FnMut(&str, Stream),
) -> ProcessEnded {
    let started = Instant::now();
    loop {
        lines.hand_over_next(POLL, each_line);
        if stop.is_raised() {
            return ProcessEnded::Stopped;
        }
        if let Some(limit) = timeout.filter(|limit| started.elapsed() >= *limit) {
            return ProcessEnded::TimedOut {
                seconds: limit.as_secs(),
            };
        }
        match running.try_wait() {
            Ok(Some(status)) => {
                return ProcessEnded::Exited {
                    success: status.success(),
                };
            }
            Ok(None) => {}
            Err(e) => return ProcessEnded::CouldNotStart(lost_text(&e)),
        }
    }
}

// The runner's text.

const NO_PROGRAM: &str = "the command is empty: there is no program to run";

/// The line after the output when a stream was still open after the grace: what came later
/// was not read.
pub const OUTPUT_NOT_ALL_READ: &str =
    "(the run's programs were stopped; output still on its way after that was not read)";

fn could_not_start_text(args: &[String], e: &std::io::Error) -> String {
    format!("could not start {}: {e}", args[0])
}

fn lost_text(e: &std::io::Error) -> String {
    format!("the system lost track of the run ({e})")
}
