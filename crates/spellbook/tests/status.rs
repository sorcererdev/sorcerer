//! The status of a root (design §6): the root shown, its steps with the holes under each and
//! what Enter does, every other root's progress, worked out from the project and never written.

mod support;

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Value, json};
use sorcerer_core::adapters::platform::process::shell_words;
use spellbook::adapters::wiring::Wired;
use spellbook::domain::record::OpenHole;
use spellbook::domain::step_status::{Trusted, status_text};
use spellbook::ports::holes_store::HolesStore;
use spellbook::ports::sequences::Sequences;
use spellbook::usecases::root_status::{IfNoRootInFile, StatusAsked, root_status};
use spellbook::usecases::run_check::run_check;
use support::*;

/// The status as the editor's server replies it, for the root and file asked.
fn status_of(wired: &Wired, root: Option<&str>, file: Option<&str>) -> Value {
    let sources = wired.input_sources();
    let deps = wired.status_deps(&sources);
    let asked = StatusAsked {
        root: root.map(str::to_string),
        file: file.map(str::to_string),
        if_no_root_in_file: IfNoRootInFile::ShowAnother,
    };
    let status = root_status(&deps, &wired.sequences.all(), &asked, Trusted::Yes).unwrap();
    serde_json::to_value(status).unwrap()
}

/// The status as an editor that may not run checks gets it.
fn status_of_untrusted(wired: &Wired, root: &str) -> Value {
    let sources = wired.input_sources();
    let deps = wired.status_deps(&sources);
    let asked = StatusAsked {
        root: Some(root.to_string()),
        file: None,
        if_no_root_in_file: IfNoRootInFile::ShowAnother,
    };
    let status = root_status(&deps, &wired.sequences.all(), &asked, Trusted::No).unwrap();
    serde_json::to_value(status).unwrap()
}

fn passing() -> Vec<String> {
    shell_words("echo all good", "echo all good")
}

/// A record of the root with one step run at this time.
fn record_worked_on(dir: &Path, feature: &str, root: &str, at: &str) {
    let path = format!(
        ".sorcerer/spellbook/records/{feature}.{}.toml",
        root.to_lowercase()
    );
    write_file(
        dir,
        &path,
        &format!(
            "root    = \"{root}\"\nfeature = \"{feature}\"\n\n[shape]\nlines = []\n\n\
             [steps.peek]\nat = \"{at}\"\n"
        ),
    );
}

/// The steps of the first flow, as the payload has them.
fn steps(status: &Value) -> &Vec<Value> {
    status["flows"][0]["steps"].as_array().unwrap()
}

/// A project of three roots: Routine with both steps done, Workout worked on, Exercise untouched.
fn three_roots() -> tempfile::TempDir {
    let dir = model_project_with_stash();
    write_file(dir.path(), ROUTINE_PATH, ROUTINE_RS);
    write_file(dir.path(), "peek/routine.txt", "routine\n");
    write_file(dir.path(), "stow/routines/routine.txt", "routines: id\n");
    write_file(dir.path(), PEEK_FILE, "workout\n");
    record_worked_on(
        dir.path(),
        "workouts",
        "Workout",
        "2026-12-01T10:00:00+00:00",
    );
    dir
}

#[test]
fn status_shows_the_root_of_the_file() {
    let dir = model_project_with_stash();
    let wired = wired_at(dir.path());
    let status = status_of(&wired, None, Some(STOW_FILE));
    assert_eq!(status["root"], "Workout", "{status}");
    let status = status_of(
        &wired,
        None,
        Some("src/features/workouts/domain/workout.rs"),
    );
    assert_eq!(status["root"], "Workout");
    let status = status_of(&wired, Some("Workout"), Some(EXERCISE_PATH));
    assert_eq!(status["root"], "Workout");
    let status = status_of(&wired, None, Some(EXERCISE_PATH));
    assert_eq!(status["root"], "Exercise");
    assert_eq!(status["feature"], "exercises");
    assert_eq!(status["label"], "exercises · Exercise");
}

#[test]
fn status_shows_the_last_root_worked_on() {
    let dir = model_project_with_stash();
    let wired = wired_at(dir.path());
    // no record: the first root model.toml finds
    assert_eq!(status_of(&wired, None, None)["root"], "Exercise");
    record_worked_on(
        dir.path(),
        "workouts",
        "Workout",
        "2026-12-01T10:00:00+00:00",
    );
    record_worked_on(
        dir.path(),
        "exercises",
        "Exercise",
        "2026-12-01T09:00:00+00:00",
    );
    assert_eq!(status_of(&wired, None, None)["root"], "Workout");
    // a later time in another offset still compares as a time
    record_worked_on(
        dir.path(),
        "exercises",
        "Exercise",
        "2026-12-01T08:00:00-05:00",
    );
    assert_eq!(status_of(&wired, None, None)["root"], "Exercise");
    // a file of no root leaves the choice to the records
    assert_eq!(
        status_of(&wired, None, Some("README.md"))["root"],
        "Exercise"
    );
}

#[test]
fn status_with_no_roots_says_so() {
    let dir = model_project_with_hand_stash(&passing());
    std::fs::remove_file(dir.path().join(EXERCISE_PATH)).unwrap();
    std::fs::remove_file(dir.path().join("src/features/workouts/domain/workout.rs")).unwrap();
    let wired = wired_at(dir.path());
    let status = status_of(&wired, None, None);
    assert_eq!(status["root"], Value::Null, "{status}");
    assert_eq!(status["roots"], json!([]));
    assert_eq!(status["flows"], json!([]));
    assert_eq!(status["done"], false);
    assert!(
        status["headline"]
            .as_str()
            .unwrap()
            .contains("no aggregates yet"),
        "{status}"
    );
    assert_eq!(
        status["start"],
        json!({"generator": "peek", "label": "Peek"})
    );
}

#[test]
fn status_lists_holes_under_their_step() {
    let dir = model_project_with_stash();
    write_file(dir.path(), PEEK_FILE, "workout\n");
    write_file(dir.path(), STOW_FILE, "workouts: id\nrows: TODO_BODY\n");
    let wired = wired_at(dir.path());
    wired
        .holes
        .replace(vec![OpenHole {
            generation: "g1".into(),
            generator: "stow".into(),
            file: STOW_FILE.into(),
            line: 2,
            name: "body".into(),
            kind: "block".into(),
            instruction: "fill it".into(),
            guide: None,
            placeholder: "TODO_BODY".into(),
            edges: String::new(),
            frame: Vec::new(),
        }])
        .unwrap();
    let status = status_of(&wired, Some("Workout"), None);
    let stow = &steps(&status)[1];
    assert_eq!(stow["status"], "partial", "{status}");
    assert_eq!(
        stow["holes"],
        json!([{
            "name": "body",
            "kind": "block",
            "file": STOW_FILE,
            "line": 2,
            "column": 7,
            "end_column": 16,
            "text": "body  workout.txt:2"
        }])
    );
    assert!(
        stow["notes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|note| !note.as_str().unwrap().contains("hole")),
        "{stow}"
    );
    assert_eq!(steps(&status)[0]["holes"], json!([]));
}

#[test]
fn status_enter_says_what_enter_does() {
    let dir = model_project_with_hand_stash(&passing());
    let wired = wired_at(dir.path());
    let status = status_of(&wired, Some("Workout"), None);
    assert_eq!(
        steps(&status)[0]["enter"],
        json!({"file": {"path": "src/features/workouts/domain/workout.rs", "line": 1}}),
        "{status}"
    );
    assert_eq!(
        steps(&status)[1]["enter"],
        json!({"say": "Peek waits for step 1."})
    );

    write_file(dir.path(), WORKOUT_TEST_FILE, "// tests\n");
    let sources = wired.input_sources();
    let deps = wired.check_deps(&sources);
    let sequence = wired.sequences.named("stash").unwrap().unwrap();
    run_check(&deps, &sequence, "Workout", 1).unwrap();
    let status = status_of(&wired, Some("Workout"), None);
    assert_eq!(
        steps(&status)[0]["enter"],
        json!({"say": "Step 1, Domain model, is done and checked. Edit its files and it opens again."})
    );
    assert_eq!(
        steps(&status)[1]["enter"],
        json!({"form": {"generator": "peek", "given": {"root": "Workout"}}})
    );
    assert_eq!(steps(&status)[0]["key"], "domain-model");
    assert_eq!(steps(&status)[0]["generator"], Value::Null);
    assert_eq!(steps(&status)[1]["key"], "peek");
}

#[test]
fn status_orders_the_roots() {
    let dir = three_roots();
    let wired = wired_at(dir.path());
    let status = status_of(&wired, None, None);
    assert_eq!(status["root"], "Workout", "{status}");
    assert_eq!(
        status["roots"],
        json!([
            {"name": "Workout", "feature": "workouts", "label": "workouts · Workout",
             "mark": "○", "progress": "1 of 2 · step 2: not started", "shown": true},
            {"name": "Exercise", "feature": "exercises", "label": "exercises · Exercise",
             "mark": "○", "progress": "0 of 2 · step 1: not started", "shown": false},
            {"name": "Routine", "feature": "routines", "label": "routines · Routine",
             "mark": "✔", "progress": "done", "shown": false}
        ])
    );
}

#[test]
fn status_says_done_when_every_step_is() {
    let dir = three_roots();
    let wired = wired_at(dir.path());
    let status = status_of(&wired, Some("Routine"), None);
    assert_eq!(status["done"], true, "{status}");
    assert_eq!(
        status["headline"],
        "All 2 steps are done and checked: nothing left to do for Routine."
    );
    let status = status_of(&wired, Some("Workout"), None);
    assert_eq!(status["done"], false);
    assert_eq!(status["headline"], "1 of 2 steps done");
}

#[test]
fn status_says_storage_is_out_of_date_when_the_record_is_stale() {
    let dir = model_project_with_stash();
    write_file(dir.path(), PEEK_FILE, "workout\n");
    write_file(dir.path(), STOW_FILE, "workouts: id\n");
    let wired = wired_at(dir.path());
    assert_eq!(
        steps(&status_of(&wired, Some("Workout"), None))[1]["status"],
        "done"
    );
    // tables approved for a model without the field Set.reps
    write_file(
        dir.path(),
        WORKOUT_RECORD,
        "root    = \"Workout\"\nfeature = \"workouts\"\n\n[shape]\nlines = [\"Set.reps: u64\"]\n\n\
         [tables]\nchanges = []\n",
    );
    let status = status_of(&wired, Some("Workout"), None);
    let stow = &steps(&status)[1];
    assert_eq!(stow["status"], "partial", "{status}");
    let note = stow["notes"][0].as_str().unwrap();
    assert!(
        note.starts_with("the model changed since its tables were approved (")
            && note.contains("Set.reps is now u32")
            && note.ends_with("): run Stow again"),
        "{note}"
    );
    assert_eq!(steps(&status)[0]["notes"], json!([]));
}

#[test]
fn a_waiting_storage_step_still_says_to_run_it_again_when_the_record_is_stale() {
    let dir = model_project_with_stash();
    write_file(dir.path(), STOW_FILE, "workouts: id\n");
    // tables approved for a model without the field Set.reps; step 1 is not done (a field
    // added to the root can break the build at the old rows file, failing step 1's check)
    write_file(
        dir.path(),
        WORKOUT_RECORD,
        "root    = \"Workout\"\nfeature = \"workouts\"\n\n[shape]\nlines = [\"Set.reps: u64\"]\n\n\
         [tables]\nchanges = []\n",
    );
    let wired = wired_at(dir.path());
    let status = status_of(&wired, Some("Workout"), None);
    let stow = &steps(&status)[1];
    assert_eq!(stow["status"], "waits", "{status}");
    assert_eq!(stow["notes"][0], "waits for step 1");
    let note = stow["notes"][1].as_str().unwrap();
    assert!(
        note.starts_with("the model changed since its tables were approved (")
            && note.ends_with(
                "): the files Stow owns are written for the old model, which may be why step \
                 1 no longer passes; run Stow again (it stops on a file it creates that is \
                 already there: the pack's notes say what to do then)"
            ),
        "{note}"
    );
    assert_eq!(
        stow["enter"],
        json!({ "form": { "generator": "stow", "given": { "root": "Workout" } } }),
        "{status}"
    );
}

/// Every file under the folder, with its bytes.
fn every_file(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            match path.is_dir() {
                true => folders.push(path),
                false => {
                    files.insert(path.display().to_string(), std::fs::read(&path).unwrap());
                }
            }
        }
    }
    files
}

#[test]
fn status_writes_nothing() {
    let dir = three_roots();
    let wired = wired_at(dir.path());
    let before = every_file(dir.path());
    status_of(&wired, None, None);
    status_of(&wired, Some("Exercise"), Some(STOW_FILE));
    assert_eq!(every_file(dir.path()), before);
}

#[test]
fn the_payload_has_exactly_the_contracts_keys() {
    let dir = model_project_with_hand_stash(&passing());
    let wired = wired_at(dir.path());
    let status = status_of(&wired, Some("Workout"), None);
    let keys = |value: &Value| -> Vec<String> {
        let mut keys: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        keys
    };
    assert_eq!(
        keys(&status),
        [
            "done", "feature", "flows", "headline", "label", "next", "problem", "root", "roots",
            "start", "trusted"
        ]
    );
    assert_eq!(keys(&status["flows"][0]), ["id", "input", "name", "steps"]);
    assert_eq!(
        keys(&steps(&status)[0]),
        [
            "check",
            "enter",
            "generator",
            "holes",
            "key",
            "line",
            "mark",
            "name",
            "notes",
            "number",
            "status"
        ]
    );
    assert_eq!(
        keys(&status["roots"][0]),
        ["feature", "label", "mark", "name", "progress", "shown"]
    );
    assert_eq!(keys(&status["next"]), ["do", "text"]);
    assert_eq!(status["flows"][0]["id"], "stash");
    assert_eq!(status["flows"][0]["input"], "root");
    assert_eq!(status["trusted"], true);
    assert_eq!(status["problem"], Value::Null);
}

#[test]
fn a_broken_record_is_the_status_problem() {
    let dir = model_project_with_stash();
    write_file(dir.path(), WORKOUT_RECORD, "root = 1\n");
    let wired = wired_at(dir.path());
    let status = status_of(&wired, Some("Workout"), None);
    let problem = status["problem"].as_str().unwrap();
    assert!(problem.contains("workouts.workout.toml"), "{problem}");
}

#[test]
fn the_status_drawn_as_lines() {
    let dir = three_roots();
    let wired = wired_at(dir.path());
    let sources = wired.input_sources();
    let deps = wired.status_deps(&sources);
    let asked = StatusAsked {
        root: None,
        file: None,
        if_no_root_in_file: IfNoRootInFile::ShowAnother,
    };
    let status = root_status(&deps, &wired.sequences.all(), &asked, Trusted::Yes).unwrap();
    assert_eq!(
        status_text(&status),
        [
            "workouts · Workout   1 of 2 steps done",
            "",
            "  ✔ 1  Peek  workout.txt",
            "  ○ 2  Stow  not started",
            "",
            "○ exercises · Exercise  0 of 2 · step 1: not started",
            "✔ routines · Routine  done",
        ]
    );
}

#[test]
fn a_file_two_roots_cover_shows_the_one_worked_on_last() {
    let dir = model_project_with_stash();
    let record = |root: &str, feature: &str, at: &str| {
        format!(
            "root    = \"{root}\"\nfeature = \"{feature}\"\n\n[shape]\nlines = []\n\n\
             [steps.peek]\nat    = \"{at}\"\nfiles = [\"peek/shared.txt\"]\n"
        )
    };
    write_file(dir.path(), "peek/shared.txt", "both\n");
    write_file(
        dir.path(),
        EXERCISE_RECORD_PATH,
        &record("Exercise", "exercises", "2026-12-01T09:00:00+00:00"),
    );
    write_file(
        dir.path(),
        WORKOUT_RECORD,
        &record("Workout", "workouts", "2026-12-01T10:00:00+00:00"),
    );
    let wired = wired_at(dir.path());
    assert_eq!(
        status_of(&wired, Some("Exercise"), None)["root"],
        "Exercise"
    );
    assert_eq!(
        status_of(&wired, None, Some("peek/shared.txt"))["root"],
        "Workout"
    );
}

#[test]
fn two_holes_with_one_placeholder_on_a_line_each_have_their_columns() {
    let dir = model_project_with_stash();
    write_file(dir.path(), PEEK_FILE, "workout\n");
    write_file(dir.path(), STOW_FILE, "fn f(a: (), b: ())\n");
    let wired = wired_at(dir.path());
    let hole = |name: &str| OpenHole {
        generation: "g1".into(),
        generator: "stow".into(),
        file: STOW_FILE.into(),
        line: 1,
        name: name.into(),
        kind: "type".into(),
        instruction: "fill it".into(),
        guide: None,
        placeholder: "()".into(),
        edges: String::new(),
        frame: Vec::new(),
    };
    wired.holes.replace(vec![hole("a"), hole("b")]).unwrap();
    let status = status_of(&wired, Some("Workout"), None);
    let columns: Vec<(Value, Value)> = steps(&status)[1]["holes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hole| (hole["column"].clone(), hole["end_column"].clone()))
        .collect();
    assert_eq!(columns, [(json!(9), json!(11)), (json!(16), json!(18))]);
}

#[test]
fn a_project_of_hundreds_of_roots_is_answered_quickly() {
    let dir = model_project_with_hundreds_of_roots();
    let wired = wired_at(dir.path());
    let started = std::time::Instant::now();
    let status = status_of(&wired, None, Some("src/features/f299/domain/thing299.rs"));
    let took = started.elapsed();
    assert_eq!(status["root"], "Thing299", "{status}");
    assert_eq!(status["roots"].as_array().unwrap().len(), 302);
    // Naming each root by a search over every root made this cubic: 2.2 s at 240 roots in a
    // release build, some 40 s at 300 in a debug one. It grows with the number of roots now:
    // about 0.33 s at 300 and 0.66 s at 600 in a release build, under 4 s at 300 in a debug one.
    assert!(took < std::time::Duration::from_secs(20), "took {took:?}");
}

#[test]
fn the_status_drawn_says_its_problem() {
    let dir = model_project_with_stash();
    write_file(dir.path(), WORKOUT_RECORD, "root = 1\n");
    let wired = wired_at(dir.path());
    let sources = wired.input_sources();
    let deps = wired.status_deps(&sources);
    let asked = StatusAsked {
        root: Some("Workout".into()),
        file: None,
        if_no_root_in_file: IfNoRootInFile::ShowAnother,
    };
    let status = root_status(&deps, &wired.sequences.all(), &asked, Trusted::Yes).unwrap();
    let lines = status_text(&status);
    assert_eq!(lines[0], "workouts · Workout   0 of 2 steps done");
    assert!(
        lines[1].starts_with("problem: .sorcerer/spellbook/records/workouts.workout.toml: "),
        "{lines:?}"
    );
    assert_eq!(lines[2], "");
}

// What to do next.

#[test]
fn next_names_the_first_step_not_started() {
    let dir = model_project_with_stash();
    write_file(dir.path(), PEEK_FILE, "workout\n");
    let wired = wired_at(dir.path());
    let status = status_of(&wired, Some("Workout"), None);
    assert_eq!(
        status["next"]["text"], "Stash: 1 of 2 done · next: Stow",
        "{status}"
    );
    assert_eq!(
        status["next"]["do"],
        json!({"form": {"generator": "stow", "given": {"root": "Workout"}}})
    );
}

#[test]
fn next_goes_to_the_first_open_hole() {
    let dir = model_project_with_stash();
    write_file(dir.path(), PEEK_FILE, "workout\n");
    write_file(dir.path(), STOW_FILE, "workouts: id\nrows: TODO_BODY\n");
    let wired = wired_at(dir.path());
    wired
        .holes
        .replace(vec![OpenHole {
            generation: "g1".into(),
            generator: "stow".into(),
            file: STOW_FILE.into(),
            line: 2,
            name: "body".into(),
            kind: "block".into(),
            instruction: "fill it".into(),
            guide: None,
            placeholder: "TODO_BODY".into(),
            edges: String::new(),
            frame: Vec::new(),
        }])
        .unwrap();
    let status = status_of(&wired, Some("Workout"), None);
    assert_eq!(
        status["next"]["text"], "Stash: 1 of 2 done · Stow: 1 hole open",
        "{status}"
    );
    assert_eq!(
        status["next"]["do"],
        json!({"hole": {"path": STOW_FILE, "line": 2, "column": 7}})
    );
}

/// The hand stash with Workout's file and its test file there, so step 1 waits only on its check.
fn hand_stash_with_files() -> tempfile::TempDir {
    let dir = model_project_with_hand_stash(&passing());
    write_file(dir.path(), WORKOUT_TEST_FILE, "// tests\n");
    dir
}

#[test]
fn next_runs_a_check_not_run() {
    let dir = hand_stash_with_files();
    let wired = wired_at(dir.path());
    let status = status_of(&wired, Some("Workout"), None);
    assert_eq!(
        status["next"]["text"], "Stash: step 1 of 3 · Domain model: run the check",
        "{status}"
    );
    assert_eq!(
        status["next"]["do"],
        json!({"check": {"sequence": "stash", "root": "Workout", "step": 1}})
    );
}

#[test]
fn an_untrusted_project_is_told_to_trust_not_to_check() {
    let dir = hand_stash_with_files();
    let wired = wired_at(dir.path());
    let status = status_of_untrusted(&wired, "Workout");
    assert_eq!(
        status["next"]["text"],
        "Stash: step 1 of 3 · Domain model: run \"spellbook trust\" to check",
        "{status}"
    );
    assert_eq!(
        status["next"]["do"],
        json!({"say": "the checks run only in a trusted project: run \"spellbook trust\" in it"})
    );
}

#[test]
fn next_when_all_is_done_opens_the_status() {
    let dir = three_roots();
    let wired = wired_at(dir.path());
    let status = status_of(&wired, Some("Routine"), None);
    assert_eq!(status["next"]["text"], "Stash: done", "{status}");
    assert_eq!(status["next"]["do"], json!({"status": {"root": "Routine"}}));
}

#[test]
fn next_says_what_is_missing() {
    let dir = model_project_with_hand_stash(&passing());
    let wired = wired_at(dir.path());
    let status = status_of(&wired, Some("Workout"), None);
    assert_eq!(
        status["next"]["text"], "Stash: step 1 of 3 · Domain model: missing workout_test.rs",
        "{status}"
    );
}

/// The stash sequence under the name `Aggregate`, and a second one, `Billing`, of one step.
fn two_sequences() -> tempfile::TempDir {
    let dir = model_project_with_stash();
    std::fs::remove_file(dir.path().join(STASH_PATH)).unwrap();
    write_file(
        dir.path(),
        ".sorcerer/spellbook/sequences/aggregate.toml",
        &STASH_TOML.replace("Stash", "Aggregate"),
    );
    write_file(
        dir.path(),
        ".sorcerer/spellbook/sequences/billing.toml",
        r#"name  = "Billing"
over  = "roots"
input = "root"

[[steps]]
name      = "Invoice"
generator = "peek"
done      = { exists = ["invoice/{= root|snake =}.txt"] }
"#,
    );
    dir
}

#[test]
fn each_step_counts_in_its_own_sequence() {
    let dir = two_sequences();
    write_file(dir.path(), PEEK_FILE, "workout\n");
    let wired = wired_at(dir.path());
    // the first sequence is half done: its next step names it, with its own counts
    let status = status_of(&wired, Some("Workout"), None);
    assert_eq!(
        status["next"]["text"], "Aggregate: 1 of 2 done · next: Stow",
        "{status}"
    );
    // the first is done: the next step is the second sequence's, counted in it alone
    write_file(dir.path(), STOW_FILE, "workouts: id\n");
    let status = status_of(&wired, Some("Workout"), None);
    assert_eq!(
        status["next"]["text"], "Billing: step 1 of 1 · next: Invoice",
        "{status}"
    );
    // both are done
    write_file(dir.path(), "invoice/workout.txt", "workout\n");
    let status = status_of(&wired, Some("Workout"), None);
    assert_eq!(
        status["next"]["text"], "Aggregate, Billing: done",
        "{status}"
    );
    assert_eq!(status["next"]["do"], json!({"status": {"root": "Workout"}}));
}

#[test]
fn there_is_no_next_when_no_root_is_shown() {
    let dir = model_project_with_stash();
    std::fs::remove_dir_all(dir.path().join("src")).unwrap();
    let wired = wired_at(dir.path());
    let status = status_of(&wired, None, None);
    assert_eq!(status["next"], Value::Null, "{status}");
}
