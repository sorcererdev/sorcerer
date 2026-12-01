//! End to end: a hole that `spellbook new` writes names its generator's guide, and conjure sends
//! that guide to the writer. Spellbook's guide path (under `.sorcerer/`) and conjure's fences
//! must agree, or the guide never reaches the model.

mod support;

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;

use chrono::{DateTime, TimeZone, Utc};
use conjure::domain::record::Attempt;
use conjure::usecases::conjure_change::{ChangeRequest, conjure_change};
use sorcerer_core::adapters::env::MapEnv;
use sorcerer_core::domain::project::Project;
use spellbook::adapters::wiring::{Wired, wired};
use spellbook::cli::main_with;
use support::*;

const COMMAND_TOML: &str =
    include_str!("../../../corpus/spellbook/bistro/spellbook/generators/command/generator.toml");
const COMMAND_PY: &str = include_str!(
    "../../../corpus/spellbook/bistro/spellbook/generators/command/templates/command.py.dt"
);
const COMMAND_TEST_PY: &str = include_str!(
    "../../../corpus/spellbook/bistro/spellbook/generators/command/templates/command__test.py.dt"
);
const MAIN: &str = "src/bistro/booking/commands/cancel_table.py";
const GUIDE: &str = ".sorcerer/spellbook/generators/command/guidance/handling.md";

#[test]
fn a_guide_spellbook_names_reaches_the_writer() {
    let dir = bistro_with_a_guided_command();
    new_command(dir.path(), "cancel_table");
    commit(dir.path(), "a new command");
    let text = std::fs::read_to_string(dir.path().join(MAIN)).unwrap();
    let hole_line = 1 + text
        .lines()
        .position(|line| line.contains("hole handle"))
        .unwrap() as u32;
    assert!(text.contains(&format!("(guide: {GUIDE})")), "{text}");

    let rig = Rig::new(dir.path(), "<goal>nothing</goal>");
    conjure_change(&ask(MAIN, hole_line), &rig.deps()).unwrap();
    let shown = rig.writer.situations()[0].clone();

    assert!(
        shown.contains(&format!(
            "The guide for this hole ({GUIDE}):\n```\n# Handling\n\nReturn early on a failure.\n"
        )),
        "{shown}"
    );
}

#[test]
fn a_function_with_one_guided_hole_sends_its_guide_from_any_of_its_lines() {
    let dir = bistro_with_a_guided_command();
    new_command(dir.path(), "cancel_table");
    commit(dir.path(), "a new command");
    let text = std::fs::read_to_string(dir.path().join(MAIN)).unwrap();
    let signature = 1 + text
        .lines()
        .position(|line| line.contains("def handle"))
        .unwrap() as u32;

    let rig = Rig::new(dir.path(), "<goal>nothing</goal>");
    conjure_change(&ask(MAIN, signature), &rig.deps()).unwrap();
    let shown = rig.writer.situations()[0].clone();

    assert!(
        shown.contains(&format!("The guide for this hole ({GUIDE}):")),
        "{shown}"
    );
}

#[test]
fn a_guide_through_a_link_or_under_a_fence_is_not_read() {
    let dir = bistro_with_a_guided_command();
    new_command(dir.path(), "cancel_table");
    write(
        dir.path(),
        ".sorcerer/config.toml",
        "[model]\nnot_evidence = [\"**/guidance/**\"]\n",
    );
    commit(dir.path(), "a new command");
    let text = std::fs::read_to_string(dir.path().join(MAIN)).unwrap();
    let hole_line = 1 + text
        .lines()
        .position(|line| line.contains("hole handle"))
        .unwrap() as u32;

    let rig = Rig::new(dir.path(), "<goal>nothing</goal>");
    conjure_change(&ask(MAIN, hole_line), &rig.deps()).unwrap();
    let shown = rig.writer.situations()[0].clone();

    assert!(
        shown.contains(&format!(
            "The guide for this hole, {GUIDE}, is one models may not read: not read."
        )),
        "{shown}"
    );
    assert!(!shown.contains("Return early"), "{shown}");
}

#[test]
fn a_guide_whose_folder_is_a_link_into_the_state_is_not_read() {
    let dir = bistro_with_a_guided_command();
    new_command(dir.path(), "cancel_table");
    let guidance = dir
        .path()
        .join(".sorcerer/spellbook/generators/command/guidance");
    std::fs::create_dir_all(dir.path().join(".sorcerer/state")).unwrap();
    std::fs::rename(&guidance, dir.path().join(".sorcerer/state/guidance")).unwrap();
    sorcerer_core::adapters::platform::paths::link_to(
        &dir.path().join(".sorcerer/state/guidance"),
        &guidance,
    )
    .unwrap();
    commit(dir.path(), "a new command");
    let text = std::fs::read_to_string(dir.path().join(MAIN)).unwrap();
    let hole_line = 1 + text
        .lines()
        .position(|line| line.contains("hole handle"))
        .unwrap() as u32;

    let rig = Rig::new(dir.path(), "<goal>nothing</goal>");
    conjure_change(&ask(MAIN, hole_line), &rig.deps()).unwrap();
    let shown = rig.writer.situations()[0].clone();

    assert!(!shown.contains("Return early"), "{shown}");
}

/// A committed copy of conjure's bistro with spellbook's `command` generator, whose `handle`
/// hole names the guide `handling`.
fn bistro_with_a_guided_command() -> tempfile::TempDir {
    let dir = git_project();
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/conjure/bistro/base");
    copy_tree(&base, dir.path());
    let generator = dir.path().join(".sorcerer/spellbook/generators/command");
    write(
        &generator,
        "generator.toml",
        &format!("{COMMAND_TOML}\n[holes.handle]\nguide = \"handling\"\n"),
    );
    write(&generator, "templates/command.py.dt", COMMAND_PY);
    write(&generator, "templates/command__test.py.dt", COMMAND_TEST_PY);
    write(
        &generator,
        "guidance/handling.md",
        "# Handling\n\nReturn early on a failure.\n",
    );
    commit(dir.path(), "bistro");
    dir
}

/// Runs `spellbook new command --set command=<name>` in the project, as a person would.
fn new_command(dir: &Path, name: &str) {
    let wire = |mut project: Project| -> sorcerer_core::Result<Wired> {
        point_at_test_grammars(&mut project.languages);
        wired(project, test_cache(), Arc::new(Noon))
    };
    let args: Vec<OsString> = ["spellbook", "new", "command", "--set"]
        .iter()
        .map(OsString::from)
        .chain([OsString::from(format!("command={name}"))])
        .collect();
    let env = MapEnv::default().with_user_dirs(dir);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = main_with(args, dir, &env, &wire, &mut out, &mut err);
    assert_eq!(code, 0, "{}", String::from_utf8_lossy(&err));
}

fn ask(file: &str, line: u32) -> ChangeRequest {
    ChangeRequest {
        file: file.into(),
        line,
        selection: None,
        finding: None,
        attempt: Attempt::First,
        situation: None,
    }
}

fn copy_tree(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if [".venv", "__pycache__", ".pytest_cache"].contains(&name.to_string_lossy().as_ref()) {
            continue;
        }
        let target = to.join(&name);
        if entry.file_type().unwrap().is_dir() {
            std::fs::create_dir_all(&target).unwrap();
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

struct Noon;

impl spellbook::ports::clock::Clock for Noon {
    fn now(&self) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 22, 12, 0, 0).unwrap()
    }
}
