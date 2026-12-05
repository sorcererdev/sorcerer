//! A small Rust project whose `[test]` runs a script standing in for a test runner: it prints
//! what a runner prints for two tests, one passing and one failing. No real runner runs.

use std::path::Path;

use sorcerer_core::adapters::platform::process::shell_words;
use tempfile::TempDir;

pub const WORKOUT: &str = "src/features/workouts/domain/workout.rs";
pub const WORKOUT_TEST: &str = "src/features/workouts/domain/workout_test.rs";

const WORKOUT_TEXT: &str = "pub struct Workout { sets: Vec<u32> }

impl Workout {
    pub fn new() -> Workout {
        Workout { sets: Vec::new() }
    }

    pub fn add_set(&mut self, weight: u32) {
        self.sets.push(weight);
    }

    pub fn clear(&mut self) {
        self.sets.clear();
    }
}
";

const WORKOUT_TEST_TEXT: &str = "use super::*;

#[test]
fn add_set_appends() {
    let mut w = Workout::new();
    w.add_set(3);
}

#[test]
fn new_is_empty() {
    let w = Workout::new();
}
";

const TESTS_SCM: &str = r#"
((attribute_item (attribute [(identifier) @_a (scoped_identifier name: (identifier) @_a)])) @test
  . [(attribute_item) (line_comment)]*
  . (function_item name: (identifier) @test.name) @test
  (#eq? @_a "test"))
"#;

/// The lines the stand-in runner prints, one a line.
const RUNNER_LINES: [&str; 8] = [
    "running 2 tests",
    "test features::workouts::domain::workout::tests::new_is_empty ... ok",
    "test features::workouts::domain::workout::tests::add_set_appends ... FAILED",
    "failures:",
    "---- features::workouts::domain::workout::tests::add_set_appends stdout ----",
    "thread 'x' panicked at src/features/workouts/domain/workout_test.rs:6:5:",
    "assertion failed: weight > 0",
    "failures:",
];

/// The stand-in runner, as the words of a command: it prints [`RUNNER_LINES`] and exits 101.
/// The ids a command adds after it are ignored (on Windows the script ends in a comment so
/// they fall inside it).
fn runner_words() -> Vec<String> {
    let unix: Vec<String> = RUNNER_LINES
        .iter()
        .map(|line| format!("echo '{line}'"))
        .collect();
    let windows: Vec<String> = RUNNER_LINES
        .iter()
        .map(|line| format!("Write-Output '{line}'"))
        .collect();
    shell_words(
        &format!("{}; exit 101", unix.join("; ")),
        &format!("{}; exit 101 #", windows.join("; ")),
    )
}

/// The `[test]` table: the pack's shape, its commands the stand-in runner.
fn test_table() -> String {
    let words = runner_words();
    let with_ids: Vec<String> = words
        .iter()
        .cloned()
        .chain(["{= ids =}".to_string()])
        .collect();
    let with_file_id: Vec<String> = words
        .iter()
        .cloned()
        .chain(["{= file_id =}".to_string()])
        .collect();
    format!(
        r#"[test]
tests_for = "{{= dir =}}/{{= stem =}}_test.rs"
test_id = "{{= code_module =}}::tests::{{= name =}}"
file_id = "{{= code_module =}}::tests::"
run_tests = {with_ids:?}
run_file = {with_file_id:?}
run_all = {words:?}
format = "lines"

[test.lines]
passed   = '^test (.+) \.\.\. ok$'
failed   = '^test (.+) \.\.\. FAILED$'
opens    = '^---- (.+) stdout ----$'
closes   = '^failures:$'
location = 'panicked at ([^ :]+):([0-9]+):[0-9]+:$'
broken   = '^error(\[E[0-9]+\])?: '
"#
    )
}

/// Makes the stand-in runner report every test passed (and exit 0), for a run after a fix.
pub fn make_the_runner_pass(root: &Path) {
    let file = root.join(".sorcerer/languages/rust/language.toml");
    let passing = shell_words(
        "echo 'test features::workouts::domain::workout::tests::add_set_appends ... ok'",
        "Write-Output 'test features::workouts::domain::workout::tests::add_set_appends ... ok' #",
    );
    let table = std::fs::read_to_string(&file).unwrap();
    let run_all = table
        .lines()
        .find(|line| line.starts_with("run_all = "))
        .unwrap()
        .to_string();
    std::fs::write(
        &file,
        table.replace(&run_all, &format!("run_all = {passing:?}")),
    )
    .unwrap();
}

/// A git project holding the workout code, its tests, the `[test]` table and `tests.scm`.
pub fn tests_project() -> TempDir {
    let d = tempfile::tempdir().unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.name", "t"],
        &["config", "user.email", "t@example.com"],
    ] {
        git(d.path(), args);
    }
    write(
        d.path(),
        ".sorcerer/languages/rust/language.toml",
        &test_table(),
    );
    write(
        d.path(),
        ".sorcerer/languages/rust/queries/tests.scm",
        TESTS_SCM,
    );
    write(d.path(), WORKOUT, WORKOUT_TEXT);
    write(d.path(), WORKOUT_TEST, WORKOUT_TEST_TEXT);
    git(d.path(), &["add", "-A"]);
    git(d.path(), &["commit", "-q", "-m", "workout"]);
    d
}

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn git(root: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .args(args)
        .current_dir(root)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}
