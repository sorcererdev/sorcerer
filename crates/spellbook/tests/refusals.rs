//! A generator's `[[refuse]]`: a shape of its values it does not write, said in the pack's own
//! sentence before anything is planned, at `spellbook new` and when sync would write an owned
//! file again. On the sisyphus-like model project, in Rust, with the `keep` generator (which
//! writes Workout's rows file) and a fixed clock.

mod support;

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;

use sorcerer_core::adapters::env::MapEnv;
use sorcerer_core::domain::project::Project;
use spellbook::adapters::wiring::{Wired, wired};
use spellbook::cli::main_with;
use support::*;

/// Refuses every table two lists below the root (Workout's `sets`), naming it and the way out.
const TWO_DEEP: &str = r#"
[[refuse]]
for  = ["t in tables.tables"]
when = "t.depth == \"2\" and t.many"
say  = "{= t.address =} is a list in a list, which keep does not write: keep {= t.field =} in {= t.parent =}'s row"
"#;

/// Runs a command in a directory: the exit code, what it printed and what it said.
fn run(dir: &Path, rest: &[&str]) -> (i32, String, String) {
    let env = MapEnv::default().with_user_dirs(dir);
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

/// The keep project with `refusals` added to its generator.
fn keep_refusing(dir: &Path, refusals: &str) {
    write_generator(
        dir,
        "keep",
        &format!("{KEEP_TOML}{refusals}"),
        &[("rows.rs.dt", ROWS_RS)],
    );
}

fn new_keep(dir: &Path) -> (i32, String, String) {
    run(
        dir,
        &["new", "keep", "--set", "root=Workout", "--set", "tables="],
    )
}

#[test]
fn a_shape_the_generator_refuses_stops_it_before_anything_is_written() {
    let dir = keep_project();
    keep_refusing(dir.path(), TWO_DEEP);
    let (code, _, err) = new_keep(dir.path());
    assert_ne!(code, 0, "{err}");
    assert!(
        err.contains(
            "Keep does not write this, so nothing was written:\n  - Workout.entries.sets is a list in a list, which keep does not write: keep sets in entries's row"
        ),
        "{err}"
    );
    assert!(!dir.path().join(ROWS_PATH).exists());
}

#[test]
fn a_refusal_that_does_not_hold_lets_the_generator_write() {
    let dir = keep_project();
    keep_refusing(dir.path(), &TWO_DEEP.replace("\\\"2\\\"", "\\\"3\\\""));
    let (code, _, err) = new_keep(dir.path());
    assert_eq!(code, 0, "{err}");
    assert!(dir.path().join(ROWS_PATH).exists());
}

#[test]
fn a_refusal_naming_a_part_no_value_has_is_refused_at_load() {
    let dir = keep_project();
    keep_refusing(dir.path(), &TWO_DEEP.replace("t.many", "t.nested"));
    let (code, _, err) = new_keep(dir.path());
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("[[refuse]] 1: "), "{err}");
    assert!(err.contains("nested"), "{err}");
}

#[test]
fn a_refusal_with_a_hole_is_refused_at_load() {
    let dir = keep_project();
    keep_refusing(
        dir.path(),
        &TWO_DEEP.replace("keep {= t.field =}", "{= ? way: line | the way out =}"),
    );
    let (code, _, err) = new_keep(dir.path());
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains("[[refuse]] 1: a refusal is said, not filled"),
        "{err}"
    );
}

#[test]
fn sync_leaves_an_owned_file_whose_values_are_refused_and_says_why() {
    let dir = kept_project();
    keep_refusing(dir.path(), TWO_DEEP);
    let (_, out, _) = run(dir.path(), &["check"]);
    assert!(
        out.contains(
            "workout_rows.rs is not kept current: Keep does not write this shape of the root:"
        ),
        "{out}"
    );
}

#[test]
fn every_sentence_is_said_once_in_the_order_given() {
    use spellbook::domain::refusals::sentences_of;
    let rendered = [
        "Workout.sets is two deep\nWorkout.notes is optional\n".to_string(),
        "\nWorkout.sets is two deep\n".to_string(),
    ];
    assert_eq!(
        sentences_of(&rendered),
        ["Workout.sets is two deep", "Workout.notes is optional"]
    );
}

#[test]
fn two_refusals_with_the_same_sentence_say_it_once() {
    let dir = keep_project();
    keep_refusing(dir.path(), &format!("{TWO_DEEP}{TWO_DEEP}"));
    let (code, _, err) = new_keep(dir.path());
    assert_ne!(code, 0, "{err}");
    assert_eq!(
        err.matches("Workout.entries.sets is a list in a list")
            .count(),
        1,
        "{err}"
    );
}

#[test]
fn a_refused_generator_planned_through_uses_stops_the_one_that_uses_it() {
    let dir = keep_project();
    keep_refusing(dir.path(), TWO_DEEP);
    let outer = r#"name     = "Outer"
language = "rust"

[inputs.root]
type   = "enum"
one_of = "roots"
label  = "Root"

[[uses]]
generator = "keep"
with      = { root = "{= root =}", tables = "" }
"#;
    write_generator(dir.path(), "outer", outer, &[]);
    let (code, _, err) = run(dir.path(), &["new", "outer", "--set", "root=Workout"]);
    assert_ne!(code, 0, "{err}");
    assert!(
        err.contains("Keep does not write this, so nothing was written:\n  - Workout.entries.sets"),
        "{err}"
    );
    assert!(!dir.path().join(ROWS_PATH).exists());
}

#[test]
fn refuse_written_as_one_table_is_refused_at_load() {
    let dir = keep_project();
    keep_refusing(dir.path(), &TWO_DEEP.replace("[[refuse]]", "[refuse]"));
    let (code, _, err) = new_keep(dir.path());
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains("refuse must be written as [[refuse]] tables"),
        "{err}"
    );
}
