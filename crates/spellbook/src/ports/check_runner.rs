//! Where a step's check runs: the project's own command, stopped at its timeout.

use std::path::Path;
use std::time::Duration;

use crate::domain::aggregate_record::CheckResult;

/// How a check ended and the last lines it printed (at most 40, its output and its error output
/// together). A check stopped at its timeout failed, and its last line says so
/// (`stopped after 600 s`); one that could not start failed with the reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckRan {
    pub result: CheckResult,
    pub output_tail: Vec<String>,
}

pub trait CheckRunner: Send + Sync {
    /// Runs the command (`args[0]` the program, no shell) in `dir`, and stops it, with every
    /// program it started, once `timeout` has passed.
    fn run(&self, args: &[String], dir: &Path, timeout: Duration) -> CheckRan;
}
