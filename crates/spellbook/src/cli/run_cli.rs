//! The program's entry: parse the arguments, find the project, run the command.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::Result;
use clap::Parser;
use sorcerer_core::adapters::project_tests::TestsAsked;
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::domain::project::Project;
use sorcerer_core::ports::env::Env;

use crate::adapters::wiring::{Wire, live};
use crate::domain::config::{SPELLBOOK_IS_OFF, spellbook_config};

use super::arguments::{Cli, Cmd, TestArgs};
use super::console::print_usage_or_error;
use super::file_arguments::relative_to_root;
use super::run_tests::{Colour, TestOutput, place_in};
use super::{
    check, doctor, fix, holes, init, list, lsp, model, new, rules, run_tests, show, status, steps,
    sync, tables, tests_for, trust,
};

/// The program's entry: runs the command in the current directory, with the real files,
/// grammars and clock.
pub fn main(args: Vec<OsString>, env: &dyn Env, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let cwd = match std::env::current_dir() {
        Ok(dir) => dir,
        Err(e) => {
            let _ = writeln!(err, "spellbook: the current directory: {e}");
            return 2;
        }
    };
    let wire = |project| live(project, env);
    main_with(args, &cwd, env, &wire, out, err)
}

/// [`main`] with the directory and the wiring given, so the tests can run a command on their
/// project with vendored grammars and a fixed clock.
#[doc(hidden)]
pub fn main_with(
    args: Vec<OsString>,
    cwd: &Path,
    env: &dyn Env,
    wire: Wire,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let code = match Cli::try_parse_from(args) {
        Ok(cli) => match run_command(cli.cmd, cwd, env, wire, out, err) {
            Ok(code) => code,
            Err(e) if sorcerer_core::error::reader_hung_up(&e) => 0,
            Err(e) => {
                let _ = writeln!(err, "spellbook: {e:#}");
                2
            }
        },
        Err(e) => print_usage_or_error(&e, out, err),
    };
    let _ = out.flush();
    let _ = err.flush();
    code
}

/// The commands that run before a project is opened: the language server (the editor sends its
/// root at initialize, and the server opens the project itself) and `init --pack` (a pack goes
/// into a folder that may have no `.sorcerer/` yet, nor git: the folder itself is the root).
fn run_before_a_project(
    cmd: &Cmd,
    cwd: &Path,
    env: &dyn Env,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Option<Result<i32>> {
    match cmd {
        Cmd::Lsp => Some(lsp::lsp(env)),
        Cmd::Init { pack, update } => {
            let root = Project::root_above(cwd).unwrap_or_else(|| cwd.to_path_buf());
            let pack = pack.as_deref();
            Some(match *update {
                true => init::update(&root, pack, out, err),
                // clap asks for --pack when there is no --update
                false => init::init(&root, pack.unwrap_or_default(), out, err),
            })
        }
        _ => None,
    }
}

fn run_command(
    cmd: Cmd,
    cwd: &Path,
    env: &dyn Env,
    wire: Wire,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32> {
    if let Some(done) = run_before_a_project(&cmd, cwd, env, out, err) {
        return done;
    }
    let project = Project::open(cwd)?;
    let works_on_code = !matches!(cmd, Cmd::Trust { .. } | Cmd::Doctor);
    if works_on_code && !spellbook_config(&project)?.enabled {
        writeln!(err, "{SPELLBOOK_IS_OFF}")?;
        return Ok(2);
    }
    match cmd {
        Cmd::Lsp | Cmd::Init { .. } => unreachable!("served above"),
        Cmd::Trust { revoke } => trust::trust(&project, env, revoke, out),
        Cmd::Doctor => doctor::doctor(&project, env, out),
        Cmd::List => list::list(&wire(project)?, out),
        Cmd::Show(args) => show::show(&wire(project)?, args, out, err),
        Cmd::New {
            generator,
            set,
            plan,
            json,
        } => {
            let request = new::NewRequest {
                generator,
                set,
                only_plan: plan,
                json,
            };
            new::new(&wire(project)?, &request, out, err)
        }
        Cmd::Holes { files, json } => {
            let files = relative_to_root(&project, cwd, &files)?;
            holes::holes(&wire(project)?, &files, json, out)
        }
        Cmd::Fix {
            at,
            rule,
            fix,
            set,
            plan,
            json,
        } => {
            let Some((file, line)) = finding_at(&project, cwd, &at)? else {
                writeln!(err, "spellbook: `{at}` is not FILE:LINE (a line from 1)")?;
                return Ok(2);
            };
            let request = fix::FixRequest {
                file,
                line,
                rule,
                fix,
                set,
                only_plan: plan,
                json,
            };
            fix::fix(&wire(project)?, &request, out, err)
        }
        Cmd::Sync(asked) => sync::sync(&wire(project)?, &sync::SyncRequest::of(asked)?, out, err),
        Cmd::Tables(asked) => tables::tables(&wire(project)?, &asked, out, err),
        Cmd::Steps(asked) => steps::steps(&wire(project)?, &asked, out, err),
        Cmd::Status(asked) => status::status(&wire(project)?, &asked, out, err),
        Cmd::Model { aggregate, json } => {
            let asked = model::asked_for(&project, cwd, aggregate)?;
            model::model(&wire(project)?, &asked, json, out, err)
        }
        Cmd::Test(asked) => {
            let tests = tests_asked(&project, cwd, &asked)?;
            run_tests::test(&wire(project)?, &tests, test_output(&asked, env), out, err)
        }
        Cmd::TestsFor { at, json } => {
            let (file, line) = place_in(&at);
            let file = relative_to_root(&project, cwd, &[file.to_path_buf()])?.remove(0);
            tests_for::tests_for(&wire(project)?, &file, line, json, out, err)
        }
        Cmd::Rules { file, json } => {
            let file = relative_to_root(&project, cwd, &[file])?.remove(0);
            rules::rules(&wire(project)?, &file, json, out)
        }
        Cmd::Check {
            files,
            since,
            baseline,
            texts,
            json,
        } => {
            if baseline {
                return check::record_baseline(&wire(project)?, json, out);
            }
            let scope = match (since, texts) {
                (_, Some(texts)) => check::CheckScope::Texts(check::texts_to_check(cwd, &texts)?),
                (Some(rev), None) => check::CheckScope::Since(rev),
                (None, None) if files.is_empty() => check::CheckScope::Project,
                (None, None) => check::CheckScope::Files(relative_to_root(&project, cwd, &files)?),
            };
            check::check(&wire(project)?, &scope, json, out)
        }
    }
}

/// How `spellbook test` prints: JSON, quickfix lines, or the lines as they come.
fn test_output(asked: &TestArgs, env: &dyn Env) -> TestOutput {
    match (asked.json, asked.quickfix) {
        (true, _) => TestOutput::Json,
        (false, true) => TestOutput::Quickfix,
        (false, false) => TestOutput::Lines {
            colour: Colour::for_stdout(env),
        },
    }
}

/// What `spellbook test` was asked: a line, a file, everything, the last run or its failures.
fn tests_asked(project: &Project, cwd: &Path, asked: &TestArgs) -> Result<TestsAsked> {
    if asked.last {
        return Ok(TestsAsked::Last);
    }
    if asked.failed {
        return Ok(TestsAsked::Failed);
    }
    let Some(at) = &asked.at else {
        return Ok(TestsAsked::All { file: None });
    };
    let (file, line) = place_in(at);
    let file = relative_to_root(project, cwd, &[file.to_path_buf()])?.remove(0);
    Ok(match line {
        Some(line) => TestsAsked::Here { file, line },
        None => TestsAsked::File { file },
    })
}

/// The file (relative to the root, with `/`) and line `spellbook fix FILE:LINE` names; `None`
/// when the argument is not `FILE:LINE`.
///
/// Example: `src/a.py:4` run from the root gives `("src/a.py", 4)`; `src/a.py` gives `None`.
fn finding_at(project: &Project, cwd: &Path, at: &str) -> Result<Option<(String, u32)>> {
    let Some((file, line)) = at
        .rsplit_once(':')
        .and_then(|(file, line)| Some((file, line.parse::<u32>().ok()?)))
    else {
        return Ok(None);
    };
    let file = relative_to_root(project, cwd, &[PathBuf::from(file)])?;
    Ok(Some((forward_slashes(&file[0]), line)))
}
