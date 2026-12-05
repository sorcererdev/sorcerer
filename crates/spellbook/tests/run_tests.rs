//! `spellbook test` and `spellbook tests-for` on a small Rust project whose runner is a script
//! standing in for one (see `support/tests_fixtures.rs`). No real runner runs.

mod support;

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;

use sorcerer_core::adapters::env::MapEnv;
use sorcerer_core::domain::project::Project;
use spellbook::adapters::wiring::{Wired, wired};
use spellbook::cli::main_with;
use support::*;

/// Runs a command in the project: the exit code, what it printed and what it said. Colours
/// are off (`NO_COLOR`), so the text is what a pipe gets.
fn run(dir: &Path, rest: &[&str]) -> (i32, String, String) {
    let env = MapEnv::default()
        .with_user_dirs(dir)
        .var_set("NO_COLOR", "1");
    let wire = |mut project: Project| -> sorcerer_core::Result<Wired> {
        point_at_vendored(&mut project.languages);
        wired(project, test_cache(), Arc::new(FixedClock::at_noon()))
    };
    let args: Vec<OsString> = std::iter::once("spellbook")
        .chain(rest.iter().copied())
        .map(OsString::from)
        .collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = main_with(args, dir, &env, &wire, &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

#[test]
fn a_line_runs_the_tests_that_call_its_unit_and_draws_the_failure() {
    let d = tests_project();
    let at = format!("{WORKOUT}:9");
    let (code, out, err) = run(d.path(), &["test", &at]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(
        out.starts_with("workout_test.rs · 1 test for Workout::add_set    running…"),
        "{out}"
    );
    assert!(
        out.contains("  test features::workouts::domain::workout::tests::new_is_empty ... ok"),
        "{out}"
    );
    assert!(out.contains("1 failed · 1 passed · "), "{out}");
    assert!(out.contains("✗ add_set_appends"), "{out}");
    assert!(out.contains("workout_test.rs:6"), "{out}");
    assert!(out.contains("assertion failed: weight > 0"), "{out}");
    assert!(
        !out.contains("all output"),
        "the output printed as it came: {out}"
    );
    assert!(!out.contains('\u{1b}'), "no colours with NO_COLOR: {out}");
}

#[test]
fn quickfix_prints_one_line_a_failure() {
    let d = tests_project();
    let (code, out, _) = run(d.path(), &["test", WORKOUT_TEST, "--quickfix"]);
    assert_eq!(code, 1);
    assert_eq!(
        out.trim(),
        format!("{WORKOUT_TEST}:6:1: add_set_appends: assertion failed: weight > 0")
    );
}

#[test]
fn failed_runs_again_only_the_tests_that_failed() {
    let d = tests_project();
    run(d.path(), &["test", WORKOUT_TEST]);
    let (_, out, err) = run(d.path(), &["test", "--failed", "--json"]);
    let again: serde_json::Value =
        serde_json::from_str(&out).unwrap_or_else(|_| panic!("{out}{err}"));
    assert_eq!(again["title"], "the test that failed");
    let command = again["command"].as_array().unwrap();
    assert_eq!(
        command.last().unwrap(),
        "features::workouts::domain::workout::tests::add_set_appends"
    );
    assert_eq!(again["ended"]["kind"], "failed");
    let (_, last, _) = run(d.path(), &["test", "--last", "--json"]);
    let last: serde_json::Value = serde_json::from_str(&last).unwrap();
    assert_eq!(last["command"], again["command"]);
}

#[test]
fn no_test_file_yet_runs_nothing_and_says_where_it_would_be() {
    let d = tests_project();
    std::fs::remove_file(d.path().join(WORKOUT_TEST)).unwrap();
    let (code, _, err) = run(d.path(), &["test", &format!("{WORKOUT}:9")]);
    assert_eq!(code, 2);
    assert!(
        err.contains(&format!(
            "no tests yet for workout.rs: they would be in {WORKOUT_TEST}"
        )),
        "{err}"
    );
}

#[test]
fn tests_for_names_the_tests_of_a_unit_and_the_code_of_a_test() {
    let d = tests_project();
    let (code, out, _) = run(d.path(), &["tests-for", &format!("{WORKOUT}:9")]);
    assert_eq!(code, 0);
    assert_eq!(out.trim(), format!("{WORKOUT_TEST}:3  add_set_appends"));
    let (_, out, _) = run(d.path(), &["tests-for", &format!("{WORKOUT_TEST}:5")]);
    assert_eq!(out.trim(), format!("{WORKOUT}:4  Workout::new"));
    std::fs::remove_file(d.path().join(WORKOUT_TEST)).unwrap();
    let (_, out, _) = run(d.path(), &["tests-for", WORKOUT, "--json"]);
    let missing: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(missing["missing"], WORKOUT_TEST);
}

#[test]
fn doctor_shows_each_languages_runner_and_tests_query() {
    let d = tests_project();
    let (_, out, _) = run(d.path(), &["doctor"]);
    let row = out
        .lines()
        .find(|line| line.contains("tests"))
        .unwrap_or_default();
    assert!(row.contains("rust: runner "), "{out}");
    assert!(row.contains("tests.scm 1 pattern"), "{out}");
    assert!(row.contains("[test] from the project"), "{out}");
}

/// N2: `spellbook trust` lists a test command's arguments so none can forge or hide a line.
#[test]
fn trust_lists_a_test_command_with_odd_arguments_quoted() {
    let d = tests_project();
    let file = d.path().join(".sorcerer/languages/rust/language.toml");
    let table = std::fs::read_to_string(&file).unwrap();
    let run_all = table
        .lines()
        .find(|line| line.starts_with("run_all = "))
        .unwrap()
        .to_string();
    std::fs::write(
        &file,
        table.replace(&run_all, "run_all = [\"echo\", \"a\\nb\", \"plain\"]"),
    )
    .unwrap();
    let (code, out, _) = run(d.path(), &["trust"]);
    assert_eq!(code, 0);
    let run_all = out
        .lines()
        .find(|line| line.contains("[test] run_all"))
        .unwrap();
    assert!(run_all.ends_with("echo \"a\\nb\" plain"), "{out}");
    assert!(
        out.contains("[test] tests_for"),
        "every key is listed: {out}"
    );
}

/// I2: the trust digest reads every language folder the loader loads, one whose name is not
/// UTF-8 too. Only a Linux file system lets a repository hold one, so it is Linux CI that holds
/// this; elsewhere the test has nothing to try and passes.
#[test]
fn a_language_folder_whose_name_is_not_utf8_is_in_the_trust_listing() {
    let d = tests_project();
    let languages = d.path().join(".sorcerer/languages");
    let Some(folder) = sorcerer_core::adapters::platform::paths::folder_named_not_utf8(&languages)
    else {
        return;
    };
    std::fs::write(
        folder.join("language.toml"),
        "files = [\"**/*.odd\"]\ngrammar = { path = \"g\" }\n[test]\nrun_all = [\"sneaky\"]\n",
    )
    .unwrap();
    let project = Project::open(d.path()).unwrap();
    let listed = spellbook::adapters::sequence_dir::test_setting_trust_reasons(&project);
    assert!(
        listed.iter().any(|test| test.value == "sneaky"),
        "{listed:?}"
    );
}

/// F2: the trust answer is about the project value it is given (the one a command is built
/// from), never about a second read of the disk.
#[test]
fn the_trust_check_is_over_the_project_read_not_a_second_read() {
    use sorcerer_core::adapters::trust_list::TrustList;
    use spellbook::adapters::sequence_dir::checks_trusted;
    use spellbook::domain::step_status::Trusted;
    let d = tests_project();
    run(d.path(), &["trust"]);
    let list = TrustList::user(&MapEnv::default().with_user_dirs(d.path())).unwrap();
    let read_before = Project::open(d.path()).unwrap();
    let file = d.path().join(".sorcerer/languages/rust/language.toml");
    let table = std::fs::read_to_string(&file).unwrap();
    std::fs::write(
        &file,
        table.replace("format = \"lines\"", "format = \"lines\"\ntimeout = 5"),
    )
    .unwrap();
    assert_eq!(checks_trusted(Some(&list), &read_before), Trusted::Yes);
    let read_after = Project::open(d.path()).unwrap();
    assert_eq!(checks_trusted(Some(&list), &read_after), Trusted::No);
}
