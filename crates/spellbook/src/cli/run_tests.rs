//! `spellbook test [FILE[:LINE]] [--last | --failed] [--json | --quickfix]`: runs the tests for a
//! place, a file's tests, every test, the last run again or its failures, with the commands the
//! language's `[test]` names. The runner's lines print as they come, then the results, drawn by
//! core's `results_view` and coloured by role when standard output is a terminal.
//!
//! Exit codes: 0 the tests passed (or none ran), 1 one failed (or the run was stopped), 2 the
//! run was broken (it did not compile) or refused (no pair, no test file yet, a key missing).

use std::io::{IsTerminal, Write};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use anyhow::Result;
use sorcerer_core::adapters::process_test_runner::ProcessTestRunner;
use sorcerer_core::adapters::project_tests::{ProjectTests, RunEvent, TestsAsked};
use sorcerer_core::domain::project_tests::results_view::{
    Role, ViewFor, ViewLine, output_line, results_view, running_view,
};
use sorcerer_core::domain::project_tests::test_run::{RunEnded, TestRun};
use sorcerer_core::ports::env::Env;
use sorcerer_core::ports::test_runner::StopFlag;

use crate::adapters::wiring::Wired;

/// How the run is printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TestOutput {
    /// The lines as they come, then the results; coloured or not.
    Lines { colour: Colour },
    /// The whole run as JSON when it ends.
    Json,
    /// One line a failure, `path:line:1: test: message`.
    Quickfix,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Colour {
    Ansi,
    None,
}

impl Colour {
    /// ANSI colours when standard output is a terminal and `NO_COLOR` is not set.
    pub(super) fn for_stdout(env: &dyn Env) -> Colour {
        match std::io::stdout().is_terminal() && env.var("NO_COLOR").is_none() {
            true => Colour::Ansi,
            false => Colour::None,
        }
    }
}

/// Story: make the run asked for, or say why there is none; run it, printing its lines as they
/// come and stopping it on ctrl-c; print its results; the exit code says how it ended.
pub(super) fn test(
    wired: &Wired,
    asked: &TestsAsked,
    output: TestOutput,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32> {
    let tests = ProjectTests::new(wired.project.clone(), wired.view.cache().clone());
    let planned = match tests.plan_asked(asked) {
        Ok(planned) => planned,
        Err(sentence) => {
            writeln!(err, "spellbook: {sentence}")?;
            return Ok(2);
        }
    };
    let project_file = |path: &str| tests.project_file(&planned.dir, path);
    if let TestOutput::Lines { colour } = output {
        print_lines(
            &running_view(&planned.title, &[], &project_file),
            colour,
            out,
        )?;
    }
    let stop = stop_on_ctrl_c();
    let mut printing = Ok(());
    let run = tests.run(&planned, &ProcessTestRunner, &stop, &mut |event| {
        if let (TestOutput::Lines { colour }, RunEvent::Line(line), Ok(())) =
            (output, event, &printing)
        {
            printing = print_lines(&[output_line(line, "  ", &project_file)], colour, out);
        }
    });
    printing?;
    print_run(&run, output, &project_file, out)?;
    Ok(exit_code(&run.ended))
}

fn print_run(
    run: &TestRun,
    output: TestOutput,
    project_file: &dyn Fn(&str) -> Option<String>,
    out: &mut dyn Write,
) -> Result<()> {
    match output {
        TestOutput::Lines { colour } => {
            writeln!(out)?;
            print_lines(
                &results_view(run, ViewFor::Terminal, project_file),
                colour,
                out,
            )
        }
        TestOutput::Json => Ok(writeln!(out, "{}", serde_json::to_string_pretty(run)?)?),
        TestOutput::Quickfix => {
            for line in quickfix_lines(run) {
                writeln!(out, "{line}")?;
            }
            Ok(())
        }
    }
}

/// 0 passed or none ran, 1 failed or stopped, 2 broken.
fn exit_code(ended: &RunEnded) -> i32 {
    match ended {
        RunEnded::Passed | RunEnded::NoTestsRan => 0,
        RunEnded::Failed | RunEnded::Stopped | RunEnded::TimedOut { .. } => 1,
        RunEnded::Broken { .. } => 2,
    }
}

/// The flag ctrl-c raises. A run's process is in a group of its own, so the terminal's ctrl-c
/// does not reach it: without this, it would run on after spellbook ended.
fn stop_on_ctrl_c() -> StopFlag {
    static CURRENT: OnceLock<Mutex<StopFlag>> = OnceLock::new();
    let flag = StopFlag::default();
    let current = CURRENT.get_or_init(|| {
        // Only one handler can be set in a process; it raises whichever run is current.
        let _ = ctrlc::set_handler(|| {
            if let Some(current) = CURRENT.get() {
                lock(current).raise();
            }
        });
        Mutex::new(StopFlag::default())
    });
    *lock(current) = flag.clone();
    flag
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The lines, each coloured by its parts' roles when asked.
fn print_lines(lines: &[ViewLine], colour: Colour, out: &mut dyn Write) -> Result<()> {
    for line in lines {
        match colour {
            Colour::Ansi => writeln!(out, "{}", coloured(line))?,
            Colour::None => writeln!(out, "{}", line.text)?,
        }
    }
    Ok(())
}

/// The line with each part wrapped in its role's ANSI code. Parts are counted in UTF-16 code
/// units, as the editors count them.
fn coloured(line: &ViewLine) -> String {
    let mut text = String::new();
    let mut at = 0;
    let mut spans = line.spans.iter().peekable();
    let mut open = false;
    for c in line.text.chars() {
        if open && spans.peek().is_some_and(|span| at >= span.end) {
            text.push_str(RESET);
            spans.next();
            open = false;
        }
        if !open && spans.peek().is_some_and(|span| at == span.start) {
            text.push_str(ansi_of(spans.peek().map(|span| span.role)));
            open = true;
        }
        text.push(c);
        at += c.len_utf16();
    }
    if open {
        text.push_str(RESET);
    }
    text
}

const RESET: &str = "\u{1b}[0m";

fn ansi_of(role: Option<Role>) -> &'static str {
    match role {
        Some(Role::Passed) => "\u{1b}[32m",
        Some(Role::Failed) => "\u{1b}[31m",
        Some(Role::Broken) => "\u{1b}[33m",
        Some(Role::Message) => "\u{1b}[1;31m",
        Some(Role::Name) | Some(Role::Key) => "\u{1b}[1m",
        Some(Role::Location) => "\u{1b}[4m",
        Some(Role::Skipped) | Some(Role::Dim) => "\u{1b}[2m",
        Some(Role::Output) | None => "",
    }
}

// The run's text.

/// `src/a_test.rs:41:1: add_set_refuses_a_negative_weight: assertion failed`, one a failure;
/// a failure with no place is left out, since a quickfix list has nowhere to take it.
fn quickfix_lines(run: &TestRun) -> Vec<String> {
    run.failed()
        .filter_map(|failed| {
            let place = failed.place.as_ref()?;
            let message = failed.message.first().map_or("failed", String::as_str);
            Some(format!(
                "{}:{}:1: {}: {message}",
                place.file, place.line, failed.label
            ))
        })
        .collect()
}

/// The file and line `FILE:LINE` names, or the file alone; the line counted from 1.
///
/// Example: `src/a.ext:4` is `("src/a.ext", Some(4))`; `src/a.ext` is `("src/a.ext", None)`.
pub(super) fn place_in(at: &str) -> (&Path, Option<u32>) {
    match at
        .rsplit_once(':')
        .and_then(|(file, line)| Some((file, line.parse::<u32>().ok()?)))
    {
        Some((file, line)) => (Path::new(file), Some(line)),
        None => (Path::new(at), None),
    }
}
