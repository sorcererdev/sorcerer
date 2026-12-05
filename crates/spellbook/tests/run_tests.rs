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
    assert_eq!(out.trim(), format!("{WORKOUT_TEST}:4  add_set_appends"));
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
