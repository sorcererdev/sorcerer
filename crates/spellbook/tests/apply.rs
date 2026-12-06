//! Applying a plan, the records, and the open holes, on a copy of bistro.

mod support;

use sorcerer_core::adapters::platform::paths::link_to;
use spellbook::domain::plan::FileStatus;
use spellbook::ports::generation_store::GenerationStore;
use spellbook::ports::holes_store::HolesStore;
use spellbook::ports::workspace::WriteRefused;
use support::*;

const MAIN: &str = "src/bistro/booking/commands/cancel_table.py";
const TEST: &str = "src/bistro/booking/commands/cancel_table__test.py";

fn read(root: &std::path::Path, rel: &str) -> String {
    std::fs::read_to_string(root.join(rel)).unwrap()
}

#[test]
fn apply_writes_the_new_files_and_records_the_generation() {
    let dir = bistro_project();
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("command", &[("command", "cancel_table")]).unwrap();
    let main_text = plan.files[1].text.clone();
    let applied = rig.apply(plan);
    assert_eq!(applied.written, [MAIN, TEST]);
    assert_eq!(applied.skipped, ["src/bistro/booking/commands/__init__.py"]);
    assert_eq!(applied.refused, None);
    assert_eq!(read(dir.path(), MAIN), main_text);
    let records = rig.apply_rig().generations.all().unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].generator, "command");
    assert_eq!(records[0].inputs["command"], "cancel_table");
    assert_eq!(records[0].files.len(), 3);
    assert_eq!(records[0].files[0].status, FileStatus::Skipped);
}

#[test]
fn holes_json_holds_the_placeholder_places() {
    let dir = bistro_project();
    let rig = PlanRig::new(dir.path());
    rig.apply(rig.plan("command", &[("command", "cancel_table")]).unwrap());
    let text = read(dir.path(), ".sorcerer/state/spellbook/holes.json");
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json["version"], 1);
    let rows: Vec<(String, String, u64)> = json["data"]["holes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["name"].as_str().unwrap().to_string(),
                row["file"].as_str().unwrap().to_string(),
                row["line"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("field".to_string(), MAIN.to_string(), 10),
            ("type".to_string(), MAIN.to_string(), 10),
            ("handle".to_string(), MAIN.to_string(), 30),
            ("field".to_string(), TEST.to_string(), 11),
        ]
    );
    assert_eq!(rig.apply_rig().holes.read().unwrap().len(), 4);
}

#[test]
fn a_file_that_appeared_after_the_plan_is_refused() {
    let dir = bistro_project();
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("command", &[("command", "cancel_table")]).unwrap();
    write_file(dir.path(), MAIN, "mine = 1\n");
    let applied = rig.apply(plan);
    assert_eq!(
        applied.refused,
        Some((MAIN.to_string(), WriteRefused::Exists))
    );
    assert!(applied.written.is_empty());
    assert_eq!(read(dir.path(), MAIN), "mine = 1\n");
    assert!(!dir.path().join(TEST).exists());
    let records = rig.apply_rig().generations.all().unwrap();
    assert_eq!(
        records[0].files.len(),
        1,
        "only the skipped file: {:?}",
        records[0].files
    );
    assert!(records[0].holes.is_empty());
}

#[test]
fn a_changed_file_edited_after_the_plan_stops_every_changed_file_before_the_first_is_written() {
    let dir = bistro_project();
    write_file(dir.path(), "src/bistro/one.py", "import os\n\nONE = 1\n");
    write_file(dir.path(), "src/bistro/two.py", "import os\n\nTWO = 2\n");
    write_generator(
        dir.path(),
        "both",
        "name = \"Both\"\nlanguage = \"python\"\n[inputs.name]\ntype = \"ident\"\nprompt = \"The name\"\n[[edits]]\ninsert = \"src/bistro/one.py\"\nat = \"end of imports\"\ntext = \"import {= name =}\"\n[[edits]]\ninsert = \"src/bistro/two.py\"\nat = \"end of imports\"\ntext = \"import {= name =}\"\n",
        &[],
    );
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("both", &[("name", "sys")]).unwrap();
    write_file(dir.path(), "src/bistro/two.py", "import os\n\nTWO = 3\n");
    let applied = rig.apply(plan);
    assert_eq!(
        applied.refused,
        Some(("src/bistro/two.py".to_string(), WriteRefused::Changed))
    );
    assert_eq!(
        read(dir.path(), "src/bistro/one.py"),
        "import os\n\nONE = 1\n"
    );
    assert!(rig.apply_rig().generations.all().unwrap().is_empty());
}

#[test]
fn write_new_refuses_a_link_out() {
    let dir = bistro_project();
    let outside = tempfile::tempdir().unwrap();
    link_to(outside.path(), &dir.path().join("src/link")).unwrap();
    write_generator(
        dir.path(),
        "tiny",
        "name = \"Tiny\"\nlanguage = \"python\"\n[inputs.name]\ntype = \"ident\"\nprompt = \"The name\"\n[[edits]]\ncreate = \"src/link/{= name =}.py\"\ntext = \"x = 1\\n\"\n",
        &[],
    );
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("tiny", &[("name", "x")]).unwrap();
    let applied = rig.apply(plan);
    assert_eq!(
        applied.refused,
        Some(("src/link/x.py".to_string(), WriteRefused::Fenced))
    );
    assert!(!outside.path().join("x.py").exists());
}

#[test]
fn folders_are_created() {
    let dir = bistro_project();
    write_generator(
        dir.path(),
        "tiny",
        "name = \"Tiny\"\nlanguage = \"python\"\n[inputs.name]\ntype = \"ident\"\nprompt = \"The name\"\n[[edits]]\ncreate = \"src/new/deep/{= name =}.py\"\ntext = \"x = 1\\n\"\n",
        &[],
    );
    let rig = PlanRig::new(dir.path());
    let applied = rig.apply(rig.plan("tiny", &[("name", "x")]).unwrap());
    assert_eq!(applied.written, ["src/new/deep/x.py"]);
    assert_eq!(read(dir.path(), "src/new/deep/x.py"), "x = 1\n");
}

#[test]
fn the_generation_record_is_one_versioned_line() {
    let dir = bistro_project();
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("command", &[("command", "cancel_table")]).unwrap();
    let id = plan.id.clone();
    rig.apply(plan);
    let text = read(dir.path(), ".sorcerer/state/spellbook/generations.jsonl");
    assert_eq!(text.lines().count(), 1);
    let line: serde_json::Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    assert_eq!(line["version"], 1);
    assert_eq!(line["id"], id.as_str());
    assert_eq!(line["files"][1]["status"], "new");
    assert_eq!(line["holes"][0]["source"], "derived");
    assert_eq!(line["at"], "2026-11-22T12:00:00Z");
}

#[test]
fn the_record_names_each_unit_written_with_both_its_fingerprints() {
    use sorcerer_core::ports::view::CodebaseView;

    let dir = bistro_project();
    let rig = PlanRig::new(dir.path());
    rig.apply(rig.plan("command", &[("command", "cancel_table")]).unwrap());
    let records = rig.apply_rig().generations.all().unwrap();
    let main = records[0].files.iter().find(|f| f.path == MAIN).unwrap();
    let path = std::path::Path::new(MAIN);
    let tokens = rig.view.token_fingerprints(path).unwrap();
    let on_disk: Vec<(String, String, String)> = rig
        .view
        .units(path)
        .unwrap()
        .into_iter()
        .map(|unit| {
            let token_fingerprint = tokens.of(&unit).unwrap().to_string();
            (unit.name, unit.fingerprint.to_string(), token_fingerprint)
        })
        .collect();
    let recorded: Vec<(String, String, String)> = main
        .units
        .iter()
        .map(|unit| {
            (
                unit.name.clone(),
                unit.fingerprint.to_string(),
                unit.tokens.unwrap().to_string(),
            )
        })
        .collect();
    assert!(!recorded.is_empty());
    assert_eq!(recorded, on_disk);
    let skipped = &records[0].files[0];
    assert!(skipped.units.is_empty(), "{skipped:?}");
    let text = read(dir.path(), ".sorcerer/state/spellbook/generations.jsonl");
    let line: serde_json::Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    assert_eq!(line["files"][1]["units"][0]["name"], recorded[0].0.as_str());
    assert_eq!(
        line["files"][1]["units"][0]["fingerprint"],
        recorded[0].1.as_str()
    );
    assert_eq!(
        line["files"][1]["units"][0]["tokens"],
        recorded[0].2.as_str()
    );
}

#[test]
fn an_insert_records_the_function_it_added_not_the_one_it_grew() {
    let dir = bistro_project();
    write_file(dir.path(), "src/grow.py", "def keep(a):\n    return a\n");
    write_generator(
        dir.path(),
        "grow",
        "name = \"Grow\"\nlanguage = \"python\"\n[inputs.name]\ntype = \"ident\"\nprompt = \"The name\"\n\
         [[edits]]\ninsert = \"src/grow.py\"\nat = \"end of parameters in keep\"\ntext = \"{= name =}=None\"\n\
         [[edits]]\ninsert = \"src/grow.py\"\nat = \"end of file\"\ntext = \"\\n\\ndef {= name =}():\\n    return 2\"\n",
        &[],
    );
    let rig = PlanRig::new(dir.path());
    let applied = rig.apply(rig.plan("grow", &[("name", "added")]).unwrap());
    assert_eq!(applied.changed, ["src/grow.py"]);
    let grown = read(dir.path(), "src/grow.py");
    assert!(grown.contains("def keep(a, added=None):"), "{grown}");
    assert!(grown.contains("def added():"), "{grown}");
    let records = rig.apply_rig().generations.all().unwrap();
    let names: Vec<&str> = records[0].files[0]
        .units
        .iter()
        .map(|unit| unit.name.as_str())
        .collect();
    assert_eq!(names, ["added"]);
}

#[test]
fn a_function_an_earlier_generation_wrote_stays_recorded_when_an_insert_grows_it() {
    let dir = bistro_project();
    write_generator(
        dir.path(),
        "make",
        "name = \"Make\"\nlanguage = \"python\"\n\
         [[edits]]\ncreate = \"src/made.py\"\ntext = \"def made(a):\\n    return a\\n\"\n",
        &[],
    );
    write_generator(
        dir.path(),
        "grow",
        "name = \"Grow\"\nlanguage = \"python\"\n[inputs.name]\ntype = \"ident\"\nprompt = \"The name\"\n\
         [[edits]]\ninsert = \"src/made.py\"\nat = \"end of parameters in made\"\ntext = \"{= name =}=None\"\n",
        &[],
    );
    let rig = PlanRig::new(dir.path());
    rig.apply(rig.plan("make", &[]).unwrap());
    rig.apply(rig.plan("grow", &[("name", "more")]).unwrap());
    assert!(read(dir.path(), "src/made.py").contains("def made(a, more=None):"));
    let records = rig.apply_rig().generations.all().unwrap();
    let names: Vec<&str> = records[1].files[0]
        .units
        .iter()
        .map(|unit| unit.name.as_str())
        .collect();
    assert_eq!(names, ["made"]);
}

/// The open holes after `new command`, as (name, file, line).
fn open_after(rig: &PlanRig, files: Option<&[std::path::PathBuf]>) -> Vec<(String, String, u32)> {
    use spellbook::usecases::open_holes::{HolesDeps, open_holes};

    let store = rig.apply_rig().holes;
    let deps = HolesDeps {
        view: &rig.view,
        holes: &store,
    };
    open_holes(&deps, files)
        .unwrap()
        .into_iter()
        .map(|hole| (hole.name, hole.file, hole.line))
        .collect()
}

fn generated() -> (tempfile::TempDir, PlanRig) {
    let dir = bistro_project();
    let rig = PlanRig::new(dir.path());
    rig.apply(rig.plan("command", &[("command", "cancel_table")]).unwrap());
    (dir, rig)
}

fn replace_in(root: &std::path::Path, rel: &str, from: &str, to: &str) {
    let text = read(root, rel);
    assert!(text.contains(from), "{from}");
    std::fs::write(root.join(rel), text.replacen(from, to, 1)).unwrap();
}

#[test]
fn open_holes_right_after_new_are_the_four_places() {
    let (_dir, rig) = generated();
    let names: Vec<String> = open_after(&rig, None)
        .into_iter()
        .map(|(n, _, _)| n)
        .collect();
    assert_eq!(names, ["field", "type", "handle", "field"]);
}

#[test]
fn a_replaced_block_placeholder_is_no_longer_open() {
    let (dir, rig) = generated();
    replace_in(
        dir.path(),
        MAIN,
        "raise NotImplementedError(\"hole handle: its first case, from the test file beside it\")",
        "return Ok(None)",
    );
    let open = open_after(&rig, None);
    assert!(open.iter().all(|(name, _, _)| name != "handle"), "{open:?}");
    assert_eq!(open.len(), 3);
}

#[test]
fn an_ident_placeholder_moved_two_lines_is_still_found() {
    let (dir, rig) = generated();
    replace_in(
        dir.path(),
        MAIN,
        "from dataclasses import dataclass\n",
        "from dataclasses import dataclass\nimport os\nimport sys\n",
    );
    let open = open_after(&rig, Some(&[std::path::PathBuf::from(MAIN)]));
    assert_eq!(
        open,
        [
            ("field".to_string(), MAIN.to_string(), 12),
            ("type".to_string(), MAIN.to_string(), 12),
            ("handle".to_string(), MAIN.to_string(), 32),
        ]
    );
}

#[test]
fn a_deleted_file_closes_its_holes() {
    let (dir, rig) = generated();
    std::fs::remove_file(dir.path().join(TEST)).unwrap();
    let open = open_after(&rig, None);
    assert!(open.iter().all(|(_, file, _)| file != TEST), "{open:?}");
    assert_eq!(open.len(), 3);
}

#[test]
fn a_file_deleted_by_hand_and_written_again_lists_its_holes_once() {
    // the deleted file's rows are kept (a stash may bring it back), so the second generation's
    // rows must replace them, not sit beside them
    let (dir, rig) = generated();
    std::fs::remove_file(dir.path().join(MAIN)).unwrap();
    std::fs::remove_file(dir.path().join(TEST)).unwrap();
    rig.apply(rig.plan("command", &[("command", "cancel_table")]).unwrap());
    let names: Vec<String> = open_after(&rig, None)
        .into_iter()
        .map(|(n, _, _)| n)
        .collect();
    assert_eq!(names, ["field", "type", "handle", "field"]);
}

#[test]
fn open_holes_keeps_filled_holes_in_holes_json() {
    let (dir, rig) = generated();
    replace_in(dir.path(), MAIN, "todo_field: object", "id: str");
    open_after(&rig, None);
    let saved = rig.apply_rig().holes.read().unwrap();
    let names: Vec<&str> = saved.iter().map(|hole| hole.name.as_str()).collect();
    assert_eq!(names, ["field", "type", "handle", "field"]);
}

#[test]
fn undoing_a_fill_opens_the_hole_again() {
    let (dir, rig) = generated();
    replace_in(dir.path(), MAIN, "todo_field: object", "id: str");
    let filled = open_after(&rig, None);
    assert_eq!(filled.len(), 2, "{filled:?}");
    replace_in(dir.path(), MAIN, "id: str", "todo_field: object");
    let undone = open_after(&rig, None);
    let names: Vec<&str> = undone.iter().map(|(name, _, _)| name.as_str()).collect();
    assert_eq!(names, ["field", "type", "handle", "field"], "{undone:?}");
}

#[test]
fn undoing_a_fill_after_the_file_grew_by_more_than_twenty_lines_opens_the_hole_again() {
    let (dir, rig) = generated();
    replace_in(dir.path(), MAIN, "todo_field: object", "id: str");
    open_after(&rig, None);
    let imports = "import os\n".repeat(25);
    replace_in(
        dir.path(),
        MAIN,
        "from dataclasses import dataclass\n",
        &format!("from dataclasses import dataclass\n{imports}"),
    );
    replace_in(dir.path(), MAIN, "id: str", "todo_field: object");
    let names: Vec<String> = open_after(&rig, None)
        .into_iter()
        .map(|(name, _, _)| name)
        .collect();
    assert_eq!(names, ["field", "type", "handle", "field"]);
}

fn neighbour(line: u32) -> spellbook::domain::record::OpenHole {
    spellbook::domain::record::OpenHole {
        generation: "g".into(),
        generator: "command".into(),
        file: "notes.txt".into(),
        line,
        name: "field".into(),
        kind: "text".into(),
        instruction: "x".into(),
        guide: None,
        placeholder: "todo_x".into(),
        edges: String::new(),
        frame: vec!["x=".into()],
    }
}

#[test]
fn two_holes_with_the_same_placeholder_on_adjacent_lines_stay_on_their_own_lines() {
    let dir = bistro_project();
    let rig = PlanRig::new(dir.path());
    std::fs::write(dir.path().join("notes.txt"), "x = 1\nx = todo_x\n").unwrap();
    rig.apply_rig()
        .holes
        .replace(vec![neighbour(1), neighbour(2)])
        .unwrap();
    let lines = |open: Vec<(String, String, u32)>| -> Vec<u32> {
        open.into_iter().map(|(_, _, line)| line).collect()
    };
    assert_eq!(lines(open_after(&rig, None)), [2]);
    let saved = rig.apply_rig().holes.read().unwrap();
    assert_eq!(
        saved.iter().map(|hole| hole.line).collect::<Vec<_>>(),
        [1, 2]
    );
    std::fs::write(dir.path().join("notes.txt"), "x = todo_x\nx = todo_x\n").unwrap();
    assert_eq!(lines(open_after(&rig, None)), [1, 2]);
}

/// A hole whose line is `x = todo_x()`, so its frame is `x=` and `()`.
fn called_placeholder() -> spellbook::domain::record::OpenHole {
    spellbook::domain::record::OpenHole {
        frame: vec!["x=".into(), "()".into()],
        ..neighbour(1)
    }
}

fn open_in_notes(text: &str) -> Vec<(String, String, u32)> {
    let dir = bistro_project();
    let rig = PlanRig::new(dir.path());
    std::fs::write(dir.path().join("notes.txt"), text).unwrap();
    rig.apply_rig()
        .holes
        .replace(vec![called_placeholder()])
        .unwrap();
    open_after(&rig, None)
}

#[test]
fn editing_the_rest_of_a_placeholders_line_keeps_the_hole_open() {
    assert_eq!(open_in_notes("x = todo_x()\n").len(), 1);
    assert_eq!(open_in_notes("x = todo_x(2)\n").len(), 1);
}

#[test]
fn wrapping_a_placeholders_line_keeps_the_hole_open() {
    assert_eq!(open_in_notes("x = todo_x(\n)\n").len(), 1);
}

const SERVICE: &str = "src/service.py";
const SERVICE_TEXT: &str = "def keep():\n    return 1\n";

/// A project with `src/service.py` and a `method` generator that inserts a function with a block
/// hole `body` at its end.
fn service_with_a_method_generator() -> (tempfile::TempDir, PlanRig) {
    service_with_a_method_inserted_at(
        "end of file",
        "\\n\\ndef {= name =}():\\n    {= ? body: block | the body =}",
    )
}

/// The same, the function inserted at `at` with this template text.
fn service_with_a_method_inserted_at(at: &str, text: &str) -> (tempfile::TempDir, PlanRig) {
    let dir = bistro_project();
    write_file(dir.path(), SERVICE, SERVICE_TEXT);
    write_generator(
        dir.path(),
        "method",
        &format!(
            "name = \"Method\"\nlanguage = \"python\"\n[inputs.name]\ntype = \"ident\"\nprompt = \"The name\"\n\
             [[edits]]\ninsert = \"{SERVICE}\"\nat = \"{at}\"\ntext = \"{text}\"\n"
        ),
        &[],
    );
    let rig = PlanRig::new(dir.path());
    (dir, rig)
}

fn open_names_and_lines(rig: &PlanRig) -> Vec<(String, u32)> {
    open_after(rig, None)
        .into_iter()
        .map(|(name, _, line)| (name, line))
        .collect()
}

#[test]
fn a_second_insert_of_a_hole_keeps_the_earlier_one_open() {
    let (dir, rig) = service_with_a_method_generator();
    rig.apply(rig.plan("method", &[("name", "cancel")]).unwrap());
    rig.apply(rig.plan("method", &[("name", "refund")]).unwrap());
    let text = read(dir.path(), "src/service.py");
    assert_eq!(text.matches("hole body:").count(), 2, "{text}");
    let open = open_names_and_lines(&rig);
    assert_eq!(open.len(), 2, "{open:?}\n{text}");
}

#[test]
fn a_filled_hole_inserted_again_is_listed_once() {
    let (dir, rig) = service_with_a_method_generator();
    rig.apply(rig.plan("method", &[("name", "cancel")]).unwrap());
    let text = read(dir.path(), "src/service.py");
    let placeholder = text
        .lines()
        .find(|line| line.contains("hole body:"))
        .unwrap();
    replace_in(dir.path(), "src/service.py", placeholder.trim(), "return 2");
    assert_eq!(open_names_and_lines(&rig), []);
    rig.apply(rig.plan("method", &[("name", "refund")]).unwrap());
    let open = open_names_and_lines(&rig);
    let text = read(dir.path(), "src/service.py");
    assert_eq!(open.len(), 1, "{open:?}\n{text}");
    assert_eq!(text.matches("hole body:").count(), 1, "{text}");
}

#[test]
fn a_generation_discarded_and_applied_again_lists_its_hole_once() {
    let (dir, rig) = service_with_a_method_generator();
    rig.apply(rig.plan("method", &[("name", "cancel")]).unwrap());
    write_file(dir.path(), SERVICE, SERVICE_TEXT);
    assert_eq!(open_names_and_lines(&rig), []);
    rig.apply(rig.plan("method", &[("name", "cancel")]).unwrap());
    let open = open_names_and_lines(&rig);
    assert_eq!(open.len(), 1, "{open:?}");
    let saved = rig.apply_rig().holes.read().unwrap();
    assert_eq!(saved.len(), 1, "{saved:?}");
}

#[test]
fn an_insert_above_an_earlier_open_hole_keeps_both_open() {
    let (dir, rig) = service_with_a_method_inserted_at(
        "start of file",
        "def {= name =}():\\n    {= ? body: block | the body =}\\n\\n\\n",
    );
    rig.apply(rig.plan("method", &[("name", "cancel")]).unwrap());
    rig.apply(rig.plan("method", &[("name", "refund")]).unwrap());
    let text = read(dir.path(), SERVICE);
    assert_eq!(text.matches("hole body:").count(), 2, "{text}");
    let lines: Vec<u32> = open_names_and_lines(&rig)
        .into_iter()
        .map(|(_, line)| line)
        .collect();
    assert_eq!(lines, [2, 4], "{text}");
}

/// The open lines after the method generator inserts `cancel` twice, with identical text.
fn open_lines_after_the_same_insert_twice(at: &str, text: &str) -> (Vec<u32>, String) {
    let (dir, rig) = service_with_a_method_inserted_at(at, text);
    rig.apply(rig.plan("method", &[("name", "cancel")]).unwrap());
    rig.apply(rig.plan("method", &[("name", "cancel")]).unwrap());
    let lines = open_names_and_lines(&rig)
        .into_iter()
        .map(|(_, line)| line)
        .collect();
    (lines, read(dir.path(), SERVICE))
}

#[test]
fn the_same_insert_twice_below_its_own_block_keeps_both_holes_open() {
    let (lines, text) = open_lines_after_the_same_insert_twice(
        "end of file",
        "\\n\\ndef {= name =}():\\n    {= ? body: block | the body =}",
    );
    assert_eq!(text.matches("hole body:").count(), 2, "{text}");
    assert_eq!(lines.len(), 2, "{lines:?}\n{text}");
}
