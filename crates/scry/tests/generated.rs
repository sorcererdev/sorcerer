//! Units spellbook wrote and nobody has edited since: a run skips them by default, and reviews
//! them again the moment anyone edits one, with `--generated`, or with `[scry] generated =
//! "review"`. The generation record is written here as spellbook writes it.
#![allow(clippy::too_many_lines)]
mod support;

use std::ffi::OsString;
use std::path::Path;

use scry::cli::main_with;
use sorcerer_core::adapters::env::MapEnv;
use sorcerer_core::domain::project::Project;
use sorcerer_core::ports::view::CodebaseView;
use support::{Doubles, StubReviewer, commit, git_project, write};
use tempfile::TempDir;

const ORDERS: &str = "def cancel(order):\n    return order.cancel()\n";

/// What a generator wrote: two functions in a new file.
const NOTES: &str = "def add_note(notes, note):\n    notes.append(note)\n    return notes\n\n\ndef list_notes(notes):\n    return notes\n";

/// A function someone wrote by hand in the generated file.
const MY_OWN: &str = "\n\ndef count_notes(notes):\n    return len(notes)\n";

/// orders.py committed, and notes.py as a generator just wrote it (not committed).
fn generated_project() -> TempDir {
    let dir = git_project();
    write(dir.path(), "orders.py", ORDERS);
    commit(dir.path(), "orders");
    write(dir.path(), "notes.py", NOTES);
    dir
}

/// Appends a generation record naming the given units of `notes.py` as they are now, each with
/// its fingerprint and token fingerprint, in the shape spellbook writes (`RecordedFile.units`).
fn record_generation(dir: &Path, names: &[&str]) {
    let (_, view) = support::project_with_vendored_grammars(dir);
    let notes = Path::new("notes.py");
    let tokens = view.token_fingerprints(notes).unwrap();
    let units: Vec<serde_json::Value> = view
        .units(notes)
        .unwrap()
        .into_iter()
        .filter(|unit| names.contains(&unit.name.as_str()))
        .map(|unit| {
            serde_json::json!({
                "name": unit.name,
                "fingerprint": unit.fingerprint,
                "tokens": tokens.of(&unit),
            })
        })
        .collect();
    assert_eq!(units.len(), names.len(), "{names:?}");
    append_record(
        dir,
        serde_json::json!([{"path": "notes.py", "lines": 7, "status": "new", "units": units}]),
    );
}

/// Appends a record of `notes.py` written before spellbook kept units: no `units` at all.
fn record_old_generation(dir: &Path) {
    append_record(
        dir,
        serde_json::json!([{"path": "notes.py", "lines": 7, "status": "new"}]),
    );
}

fn append_record(dir: &Path, files: serde_json::Value) {
    let line = serde_json::json!({
        "version": 1,
        "id": "e13b85a3",
        "at": "2026-11-28T12:00:00Z",
        "generator": "crud",
        "inputs": {},
        "files": files,
        "holes": [],
    });
    let path = dir.join(".sorcerer/state/spellbook/generations.jsonl");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let before = std::fs::read_to_string(&path).unwrap_or_default();
    std::fs::write(&path, format!("{before}{line}\n")).unwrap();
}

struct Ran {
    code: i32,
    out: String,
}

/// `scry ARGS` in DIR with the doubles D.
fn scry(dir: &Path, d: &Doubles, a: &[&str]) -> Ran {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let args: Vec<OsString> = std::iter::once("scry")
        .chain(a.iter().copied())
        .map(OsString::from)
        .collect();
    let code = main_with(
        args,
        dir,
        &MapEnv::default(),
        &mut out,
        &mut err,
        100,
        |_: &Project| Ok(d),
    );
    Ran {
        code,
        out: String::from_utf8(out).unwrap(),
    }
}

/// The units the reviewer was sent, by name, in order.
fn sent(d: &Doubles) -> Vec<String> {
    d.reviewer
        .asks()
        .iter()
        .flat_map(|ask| ask.units.iter().map(|unit| unit.name.clone()))
        .collect()
}

#[test]
fn a_generated_unit_nobody_touched_is_skipped_and_counted() {
    let dir = generated_project();
    record_generation(dir.path(), &["add_note", "list_notes"]);
    let d = Doubles::new(dir.path(), StubReviewer::new());
    let r = scry(dir.path(), &d, &[]);
    assert!(sent(&d).is_empty(), "{:?}", sent(&d));
    assert_eq!(
        (r.code, r.out.as_str()),
        (0, "0 findings, 0 units looked at, 2 as generated, $0.00\n")
    );
}

#[test]
fn the_same_unit_edited_by_one_character_is_reviewed() {
    let dir = generated_project();
    record_generation(dir.path(), &["add_note", "list_notes"]);
    write(
        dir.path(),
        "notes.py",
        &NOTES.replace(
            "    return notes\n\n\ndef list",
            "    return note\n\n\ndef list",
        ),
    );
    let d = Doubles::new(dir.path(), StubReviewer::new());
    let r = scry(dir.path(), &d, &[]);
    assert_eq!(sent(&d), ["add_note"]);
    assert_eq!(
        r.out,
        "0 findings, 1 unit looked at, 1 as generated, $0.04\n"
    );
}

#[test]
fn a_generated_unit_a_formatter_reflowed_is_still_skipped() {
    let dir = generated_project();
    record_generation(dir.path(), &["add_note", "list_notes"]);
    write(
        dir.path(),
        "notes.py",
        &NOTES.replace("notes.append(note)", "notes.append( note )"),
    );
    let d = Doubles::new(dir.path(), StubReviewer::new());
    let r = scry(dir.path(), &d, &[]);
    assert!(sent(&d).is_empty(), "{:?}", sent(&d));
    assert_eq!(
        r.out,
        "0 findings, 0 units looked at, 2 as generated, $0.00\n"
    );
}

#[test]
fn a_reflowed_unit_with_one_token_changed_is_reviewed() {
    let dir = generated_project();
    record_generation(dir.path(), &["add_note", "list_notes"]);
    write(
        dir.path(),
        "notes.py",
        &NOTES.replace("notes.append(note)", "notes.append( notes )"),
    );
    let d = Doubles::new(dir.path(), StubReviewer::new());
    scry(dir.path(), &d, &[]);
    assert_eq!(sent(&d), ["add_note"]);
}

#[test]
fn a_hand_written_unit_beside_generated_ones_is_reviewed() {
    let dir = generated_project();
    record_generation(dir.path(), &["add_note", "list_notes"]);
    write(dir.path(), "notes.py", &format!("{NOTES}{MY_OWN}"));
    let d = Doubles::new(dir.path(), StubReviewer::new());
    let r = scry(dir.path(), &d, &[]);
    assert_eq!(sent(&d), ["count_notes"]);
    assert_eq!(
        r.out,
        "0 findings, 1 unit looked at, 2 as generated, $0.04\n"
    );
    let ask = &d.reviewer.asks()[0];
    assert!(
        ask.diff.contains("def add_note"),
        "the call still sees the generated code beside it: {}",
        ask.diff
    );
}

#[test]
fn an_old_record_with_no_fingerprints_is_reviewed() {
    let dir = generated_project();
    record_old_generation(dir.path());
    let d = Doubles::new(dir.path(), StubReviewer::new());
    let r = scry(dir.path(), &d, &[]);
    assert_eq!(sent(&d), ["add_note", "list_notes"]);
    assert_eq!(r.out, "0 findings, 2 units looked at, $0.04\n");
}

#[test]
fn the_generated_flag_reviews_them() {
    let dir = generated_project();
    record_generation(dir.path(), &["add_note", "list_notes"]);
    let d = Doubles::new(dir.path(), StubReviewer::new());
    let r = scry(dir.path(), &d, &["--generated"]);
    assert_eq!(sent(&d), ["add_note", "list_notes"]);
    assert_eq!(r.out, "0 findings, 2 units looked at, $0.04\n");
}

#[test]
fn the_config_key_reviews_them() {
    let dir = generated_project();
    record_generation(dir.path(), &["add_note", "list_notes"]);
    write(
        dir.path(),
        ".sorcerer/config.toml",
        "[scry]\ngenerated = \"review\"\n",
    );
    let d = Doubles::new(dir.path(), StubReviewer::new());
    let r = scry(dir.path(), &d, &[]);
    assert_eq!(sent(&d), ["add_note", "list_notes"]);
    assert_eq!(r.out, "0 findings, 2 units looked at, $0.04\n");
}

#[test]
fn json_ends_with_the_counts() {
    let dir = generated_project();
    record_generation(dir.path(), &["add_note", "list_notes"]);
    write(dir.path(), "notes.py", &format!("{NOTES}{MY_OWN}"));
    let d = Doubles::new(dir.path(), StubReviewer::new());
    let r = scry(dir.path(), &d, &["--json"]);
    let last: serde_json::Value = serde_json::from_str(r.out.lines().last().unwrap()).unwrap();
    assert_eq!(
        last,
        serde_json::json!({"summary": {"findings": 0, "looked_at": 1, "as_generated": 2, "spent": 0.04}})
    );
}

#[test]
fn the_run_log_names_the_generation() {
    let dir = generated_project();
    record_generation(dir.path(), &["add_note", "list_notes"]);
    let d = Doubles::new(dir.path(), StubReviewer::new());
    scry(dir.path(), &d, &[]);
    let runs = dir.path().join(".sorcerer/state/scry/runs");
    let log = std::fs::read_dir(&runs)
        .unwrap()
        .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
        .next()
        .unwrap();
    assert!(
        log.contains(
            "- `notes.py`: in; as generated by crud e13b85a3: `add_note` (1-3), `list_notes` (6-7)"
        ),
        "{log}"
    );
    assert!(
        log.contains("0 findings shown, 0 units looked at, 2 as generated, $0.00, exit 0"),
        "{log}"
    );
}
