//! Where a project's tests run: the runner's command started, its lines handed over as they
//! arrive, and stopped on request or at its timeout. The process adapter is
//! `adapters/process_test_runner.rs`; a test passes a fake that says what a runner would.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::domain::project_tests::test_run::{ProcessEnded, Stream};

/// A flag one thread raises to stop a run another thread is waiting on. Cloning shares it.
#[derive(Debug, Clone, Default)]
pub struct StopFlag(Arc<AtomicBool>);

impl StopFlag {
    /// Asks the run to stop.
    pub fn raise(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// Whether the run was asked to stop.
    pub fn is_raised(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

pub trait TestRunner: Send + Sync {
    /// Runs the command (`args[0]` the program, no shell, no terminal) in `dir`, handing each
    /// line of its output and its error output to `each_line` as it arrives, until it ends,
    /// `stop` is raised, or `timeout` has passed (none: no time limit). Stopping it stops
    /// every program it started. Answers how it ended.
    fn run(
        &self,
        args: &[String],
        dir: &Path,
        timeout: Option<Duration>,
        stop: &StopFlag,
        each_line: &mut dyn FnMut(&str, Stream),
    ) -> ProcessEnded;
}
