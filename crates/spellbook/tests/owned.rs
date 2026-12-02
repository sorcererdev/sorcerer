//! Owned files: a generator's `owned = true` create writes a file whole, with a first line saying
//! spellbook owns it and an entry in `.sorcerer/spellbook/owned.toml`; `spellbook sync` writes
//! it again whenever its template would now give something else (formatting aside), leaves it
//! while its root does not read or its record is stale, and never touches a file it does not
//! own. On the sisyphus-like model project, in Rust, with the vendored grammars and a fixed
//! clock.

mod support;

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;

use sorcerer_core::adapters::env::MapEnv;
use sorcerer_core::domain::project::Project;
use spellbook::adapters::wiring::{Wired, wired};
use spellbook::cli::main_with;
use support::*;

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

fn read(dir: &Path, rel: &str) -> String {
    std::fs::read_to_string(dir.join(rel)).unwrap()
}

fn sync_check(dir: &Path) -> (i32, String) {
    let (code, out, _) = run(dir, &["sync", "--check"]);
    (code, out)
}

#[test]
fn an_owned_create_writes_the_header_and_registers_it() {
    let dir = kept_project();
    let rows = read(dir.path(), ROWS_PATH);
    assert_eq!(rows.lines().next(), Some(HEADER));
    assert!(
        rows.contains("vec![\"workouts\", \"entries\", \"sets\", ]"),
        "{rows}"
    );
    let owned = read(dir.path(), OWNED_TOML);
    assert!(owned.starts_with("# The files spellbook owns."), "{owned}");
    assert!(
        owned.contains(&format!(
            "[\"{ROWS_PATH}\"]\ngenerator = \"keep\"\ninputs    = {{ root = \"Workout\", tables = \"\" }}\n"
        )),
        "{owned}"
    );
    assert_eq!(
        sync_check(dir.path()),
        (0, "owned files up to date (1 file)\n".into())
    );
}

#[test]
fn an_owned_edit_with_a_hole_is_refused_at_load() {
    let dir = keep_project();
    write_file(
        dir.path(),
        TEMPLATE_PATH,
        "pub fn f() {\n    {= ? to_rows: block | the mapping =}\n}\n",
    );
    let (code, _, err) = run(dir.path(), &["new", "keep", "--set", "root=Workout"]);
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains("generator keep (templates/rows.rs.dt): the hole to_rows is filled by someone, and [[edits]] 1 owns the file"),
        "{err}"
    );
}

#[test]
fn an_owned_edit_with_on_exists_copy_or_each_is_refused() {
    for (key, line) in [
        ("on_exists", "on_exists = \"skip\""),
        ("each", "each = \"root\""),
    ] {
        let dir = keep_project();
        write_generator(
            dir.path(),
            "keep",
            &KEEP_TOML.replace("owned    = true", &format!("owned    = true\n{line}")),
            &[("rows.rs.dt", ROWS_RS)],
        );
        let (_, _, err) = run(dir.path(), &["new", "keep", "--set", "root=Workout"]);
        assert!(
            err.contains(&format!(
                "[[edits]] 1: owned = true goes without {key}: spellbook writes an owned file again"
            )),
            "{key}: {err}"
        );
    }
    let dir = keep_project();
    write_generator(
        dir.path(),
        "keep",
        &KEEP_TOML.replace("template = \"rows.rs.dt\"", "copy = \"files/rows.rs\""),
        &[],
    );
    write_file(
        dir.path(),
        ".sorcerer/spellbook/generators/keep/files/rows.rs",
        "fn f() {}\n",
    );
    let (_, _, err) = run(dir.path(), &["new", "keep", "--set", "root=Workout"]);
    assert!(err.contains("owned = true goes without copy"), "{err}");
}

#[test]
fn a_language_without_comments_cannot_own_a_file() {
    let dir = keep_project();
    write_generator(
        dir.path(),
        "keep",
        &KEEP_TOML.replace("_rows.rs\"", "_rows.unknownext\""),
        &[("rows.rs.dt", "plain text\n")],
    );
    let (code, _, err) = run(
        dir.path(),
        &["new", "keep", "--set", "root=Workout", "--set", "tables="],
    );
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains("src/features/workouts/adapters/workout_rows.unknownext cannot be owned: its language has no comments"),
        "{err}"
    );
    assert!(!dir.path().join(OWNED_TOML).exists());
}

#[test]
fn sync_writes_an_owned_file_again_when_the_template_changes() {
    let dir = kept_project();
    write_file(
        dir.path(),
        TEMPLATE_PATH,
        &ROWS_RS.replace("The tables of one", "The tables of each"),
    );
    let (code, out, err) = run(dir.path(), &["sync"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        out,
        format!("sync (1 file changed)\n  ~ {ROWS_PATH}  (owned by keep: +1 \u{2212}1)\n")
    );
    assert!(read(dir.path(), ROWS_PATH).contains("The tables of each workout."));
    assert_eq!(sync_check(dir.path()).0, 0);
}

#[test]
fn sync_check_lists_a_stale_owned_file_and_exits_1() {
    let dir = kept_project();
    let before = read(dir.path(), ROWS_PATH);
    write_file(
        dir.path(),
        TEMPLATE_PATH,
        &ROWS_RS.replace("tables()", "table_names()"),
    );
    let (code, out) = sync_check(dir.path());
    assert_eq!(code, 1);
    assert_eq!(
        out,
        format!(
            "{ROWS_PATH} is out of date (+1 \u{2212}1)  (run spellbook sync: spellbook owns it)\nnothing written (--check)\n"
        )
    );
    assert_eq!(read(dir.path(), ROWS_PATH), before);
}

#[test]
fn owned_file_reflowed_is_not_stale() {
    let dir = kept_project();
    let rows = read(dir.path(), ROWS_PATH);
    let reflowed = rows
        .replace(
            "vec![\"workouts\", ",
            "vec![\n        \"workouts\",\n        ",
        )
        .replace("\"sets\", ]", "\"sets\"\n    ]")
        .replace(
            "pub fn refused() -> RepoError {\n",
            "pub fn refused()\n    -> RepoError\n{\n",
        );
    assert_ne!(reflowed, rows);
    write_file(dir.path(), ROWS_PATH, &reflowed);
    assert_eq!(sync_check(dir.path()).0, 0);
    let (_, out, _) = run(dir.path(), &["sync"]);
    assert_eq!(out, "owned files up to date (1 file)\n");
    assert_eq!(read(dir.path(), ROWS_PATH), reflowed);
}

#[test]
fn owned_file_with_a_changed_string_is_stale() {
    let dir = kept_project();
    let rows = read(dir.path(), ROWS_PATH);
    write_file(
        dir.path(),
        ROWS_PATH,
        &rows.replace("Corrupt(\"Workout\"", "Corrupt(\"Work out\""),
    );
    assert_eq!(sync_check(dir.path()).0, 1);
}

#[test]
fn a_hand_edit_is_written_again() {
    let dir = kept_project();
    let rows = read(dir.path(), ROWS_PATH);
    write_file(
        dir.path(),
        ROWS_PATH,
        &rows.replace("RepoError::Corrupt", "RepoError::Missing"),
    );
    let (code, out, err) = run(dir.path(), &["sync"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains(&format!("~ {ROWS_PATH}  (owned by keep: +1 \u{2212}1)")),
        "{out}"
    );
    assert_eq!(read(dir.path(), ROWS_PATH), rows);
}

#[test]
fn owned_file_is_left_when_the_root_does_not_read() {
    let dir = kept_project();
    let rows = read(dir.path(), ROWS_PATH);
    write_file(dir.path(), TEMPLATE_PATH, &ROWS_RS.replace("one", "each"));
    write_file(
        dir.path(),
        "src/features/workouts/domain/workout.rs",
        "pub struct Workout {\n    id: WorkoutId,\n    owner:",
    );
    let (code, out, err) = run(dir.path(), &["sync"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains(&format!("{ROWS_PATH} is not kept current:")),
        "{out}"
    );
    assert_eq!(read(dir.path(), ROWS_PATH), rows);
    let (_, json, _) = run(dir.path(), &["check", "--json"]);
    let report: serde_json::Value = serde_json::from_str(&json).unwrap();
    let rules: Vec<&str> = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|finding| finding["file"] == ROWS_PATH)
        .map(|finding| finding["rule"].as_str().unwrap())
        .collect();
    assert_eq!(rules, ["owned-broken"]);
}

#[test]
fn owned_file_waits_while_the_record_is_stale() {
    let dir = kept_project();
    let rows = read(dir.path(), ROWS_PATH);
    write_file(dir.path(), TEMPLATE_PATH, &ROWS_RS.replace("one", "each"));
    let workout = read(dir.path(), "src/features/workouts/domain/workout.rs");
    write_file(
        dir.path(),
        "src/features/workouts/domain/workout.rs",
        &workout.replace(
            "    notes: Option<String>,\n    entries",
            "    notes: Option<String>,\n    place: String,\n    entries",
        ),
    );
    let (code, out, err) = run(dir.path(), &["sync"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains(&format!(
            "{ROWS_PATH} waits: the model changed since its tables were approved ("
        )),
        "{out}"
    );
    assert!(out.contains("; run keep again"), "{out}");
    assert_eq!(read(dir.path(), ROWS_PATH), rows);
    let (_, json, _) = run(dir.path(), &["check", "--json"]);
    let report: serde_json::Value = serde_json::from_str(&json).unwrap();
    let waits = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|finding| finding["file"] == ROWS_PATH)
        .unwrap();
    assert_eq!(waits["rule"], "owned-waits");
}

#[test]
fn the_keeper_follows_the_approved_tables_not_the_entry() {
    let dir = kept_project();
    let (code, _, err) = run(
        dir.path(),
        &[
            "new",
            "stow",
            "--set",
            "root=Workout",
            "--set",
            "tables=Workout.entries=logged_entries",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(read(dir.path(), OWNED_TOML).contains("tables = \"\""));
    let (code, _, err) = run(dir.path(), &["sync"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        read(dir.path(), ROWS_PATH).contains("\"logged_entries\""),
        "{}",
        read(dir.path(), ROWS_PATH)
    );
}

#[test]
fn an_unregistered_file_stops_the_owned_create() {
    let dir = keep_project();
    write_file(dir.path(), ROWS_PATH, "pub fn by_hand() {}\n");
    let (code, _, err) = run(
        dir.path(),
        &["new", "keep", "--set", "root=Workout", "--set", "tables="],
    );
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains(&format!(
            "{ROWS_PATH} is there, and spellbook does not own it; nothing was written (to have spellbook own it, run spellbook sync --own keep"
        )),
        "{err}"
    );
    assert_eq!(read(dir.path(), ROWS_PATH), "pub fn by_hand() {}\n");
    assert!(!dir.path().join(OWNED_TOML).exists());
}

#[test]
fn a_file_whose_owned_line_was_removed_is_left() {
    let dir = kept_project();
    let rows = read(dir.path(), ROWS_PATH);
    let taken_back = rows.lines().skip(1).collect::<Vec<_>>().join("\n") + "\n// mine now\n";
    write_file(dir.path(), ROWS_PATH, &taken_back);
    let (code, out, err) = run(dir.path(), &["sync"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("has no spellbook:owned line"), "{out}");
    assert_eq!(read(dir.path(), ROWS_PATH), taken_back);
}

#[test]
fn an_unregistered_file_is_never_touched_by_sync() {
    let dir = keep_project();
    write_file(
        dir.path(),
        ROWS_PATH,
        &format!("{HEADER}\npub fn by_hand() {{}}\n"),
    );
    let (code, out, err) = run(dir.path(), &["sync"]);
    assert_eq!(
        (code, out.as_str()),
        (
            0,
            "no regions here: declare them in .sorcerer/spellbook/regions.toml\n"
        ),
        "{err}"
    );
    assert!(read(dir.path(), ROWS_PATH).contains("by_hand"));
}

#[test]
fn sync_own_takes_a_file_over() {
    let dir = keep_project();
    write_file(dir.path(), ROWS_PATH, "pub fn by_hand() {}\n");
    let own = [
        "sync",
        "--own",
        "keep",
        "--set",
        "root=Workout",
        "--set",
        "tables=",
    ];
    let (code, out, err) = run(dir.path(), &[&own[..], &["--plan"]].concat());
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("-pub fn by_hand() {}\n"), "{out}");
    assert!(out.ends_with("nothing written (--plan)\n"), "{out}");
    assert_eq!(read(dir.path(), ROWS_PATH), "pub fn by_hand() {}\n");
    assert!(!dir.path().join(OWNED_TOML).exists());
    let (code, out, err) = run(dir.path(), &own);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains(&format!("~ {ROWS_PATH}  (owned by keep")),
        "{out}"
    );
    assert!(out.contains(&format!("+ {OWNED_TOML}")), "{out}");
    assert_eq!(read(dir.path(), ROWS_PATH).lines().next(), Some(HEADER));
    assert!(read(dir.path(), OWNED_TOML).contains(ROWS_PATH));
    assert_eq!(sync_check(dir.path()).0, 0);
}

#[test]
fn rerunning_the_generator_rewrites_and_updates_the_entry() {
    let dir = kept_project();
    write_file(dir.path(), TEMPLATE_PATH, &ROWS_RS.replace("one", "each"));
    let (code, out, err) = run(
        dir.path(),
        &[
            "new",
            "keep",
            "--set",
            "root=Workout",
            "--set",
            "tables=Workout.entries=logged_entries",
        ],
    );
    assert_eq!(code, 0, "{err}\n{out}");
    assert!(read(dir.path(), ROWS_PATH).contains("each workout"));
    assert!(read(dir.path(), ROWS_PATH).contains("\"logged_entries\""));
    assert!(
        read(dir.path(), OWNED_TOML).contains("tables = \"Workout.entries=logged_entries\""),
        "{}",
        read(dir.path(), OWNED_TOML)
    );
    assert_eq!(sync_check(dir.path()).0, 0);
}

#[test]
fn a_deleted_owned_file_is_written_new() {
    let dir = kept_project();
    let rows = read(dir.path(), ROWS_PATH);
    std::fs::remove_file(dir.path().join(ROWS_PATH)).unwrap();
    let (code, out, err) = run(dir.path(), &["sync"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains(&format!("+ {ROWS_PATH}")), "{out}");
    assert_eq!(read(dir.path(), ROWS_PATH), rows);
}

#[test]
fn a_stale_owned_file_is_a_finding_with_the_sync_fix() {
    let dir = kept_project();
    write_file(dir.path(), TEMPLATE_PATH, &ROWS_RS.replace("one", "each"));
    let (code, json, _) = run(dir.path(), &["check", "--json"]);
    assert_eq!(code, 1);
    let report: serde_json::Value = serde_json::from_str(&json).unwrap();
    let finding = &report["findings"][0];
    assert_eq!(finding["rule"], "owned-stale");
    assert_eq!(finding["file"], ROWS_PATH);
    assert_eq!(finding["line"], 1);
    assert_eq!(finding["fixes"][0]["generator"], "sync");
    assert_eq!(finding["fixes"][0]["label"], "Write it again");
    assert_eq!(finding["fixes"][0]["inputs"]["file"], ROWS_PATH);
    let (code, out, err) = run(dir.path(), &["fix", &format!("{ROWS_PATH}:1")]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains(&format!("~ {ROWS_PATH}  (owned by keep")),
        "{out}"
    );
    assert_eq!(sync_check(dir.path()).0, 0);
}

#[test]
fn rustfmt_reflow_is_not_stale() {
    let dir = kept_project();
    let rendered = read(dir.path(), ROWS_PATH);
    let rustfmt = std::process::Command::new("rustfmt")
        .args(["--edition", "2024"])
        .arg(dir.path().join(ROWS_PATH))
        .status();
    match rustfmt {
        Ok(status) if status.success() => {}
        other => {
            println!("rustfmt is not here ({other:?}); the reflow is not checked");
            return;
        }
    }
    let formatted = read(dir.path(), ROWS_PATH);
    assert_ne!(formatted, rendered, "rustfmt should have reflowed the file");
    let (code, out) = sync_check(dir.path());
    assert_eq!(
        (code, out.as_str()),
        (0, "owned files up to date (1 file)\n")
    );
}

#[test]
fn doctor_counts_the_owned_files() {
    let dir = kept_project();
    let (_, out, _) = run(dir.path(), &["doctor"]);
    assert!(
        out.contains("owned files")
            && out.contains(&format!(
                "1 file ({ROWS_PATH}); spellbook sync --check says which are out of date"
            )),
        "{out}"
    );
}

#[test]
fn a_crlf_owned_file_is_up_to_date_and_written_again_in_crlf() {
    let dir = kept_project();
    let crlf = read(dir.path(), ROWS_PATH).replace('\n', "\r\n");
    write_file(dir.path(), ROWS_PATH, &crlf);
    assert_eq!(
        sync_check(dir.path()),
        (0, "owned files up to date (1 file)\n".into())
    );
    write_file(dir.path(), TEMPLATE_PATH, &ROWS_RS.replace("one", "each"));
    let (code, _, err) = run(dir.path(), &["sync"]);
    assert_eq!(code, 0, "{err}");
    let written = read(dir.path(), ROWS_PATH);
    assert!(written.contains("each workout.\r\n"), "{written:?}");
    assert!(!written.replace("\r\n", "").contains('\n'), "{written:?}");
    assert_eq!(sync_check(dir.path()).0, 0);
}

#[test]
fn an_owned_edit_that_uses_the_timestamp_is_refused_at_load() {
    let dir = keep_project();
    write_file(
        dir.path(),
        TEMPLATE_PATH,
        "// made at {= timestamp =}\npub fn f() {}\n",
    );
    let (code, _, err) = run(dir.path(), &["new", "keep", "--set", "root=Workout"]);
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains("[[edits]] 1: owned = true goes without the built-in timestamp"),
        "{err}"
    );
}

#[test]
fn sync_says_how_many_owned_files_it_left() {
    let dir = kept_project();
    write_file(
        dir.path(),
        "src/features/workouts/domain/workout.rs",
        "pub struct Workout {\n    id: WorkoutId,\n    owner:",
    );
    let (code, out, _) = run(dir.path(), &["sync"]);
    assert_eq!(code, 0);
    assert!(
        out.starts_with("owned files up to date (0 of 1; 1 left)\n"),
        "{out}"
    );
}

#[test]
fn a_broken_owned_list_stops_sync_with_exit_2_and_names_the_file_once() {
    let dir = kept_project();
    write_file(dir.path(), OWNED_TOML, "[\"a.rs\"\ngenerator = 1\n");
    let (code, _, err) = run(dir.path(), &["sync"]);
    assert_eq!(code, 2, "{err}");
    let (code, _, err) = run(dir.path(), &["check"]);
    assert_eq!(code, 2, "{err}");
    assert_eq!(err.matches(OWNED_TOML).count(), 2, "{err}");
}
