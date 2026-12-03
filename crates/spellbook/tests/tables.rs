//! An aggregate's tables, laid out by rule from the model and the pack's `[tables]` conventions,
//! with the person's changes applied: the screen, the stops and the datum templates read.

mod support;

use std::path::Path;

use serde_json::{Value, json};
use spellbook::adapters::generator_dir::{project_model_conventions, project_tables};
use spellbook::domain::model_conventions::read_model_conventions;
use spellbook::domain::table_changes::TableChanges;
use spellbook::domain::table_layout::{
    Judgement, LayoutStop, OtherRecord, OtherTables, RowStatus, TableLayout,
};
use spellbook::domain::table_layout_text::{layout_stop_text, tables_text};
use spellbook::usecases::find_aggregates::find_aggregates;
use support::*;

const WORKOUT_PATH: &str = "src/features/workouts/domain/workout.rs";
const EXERCISE_REPO: &str = "src/features/exercises/ports/exercise_repo.rs";

/// The sisyphus-like project with Exercise's repository written, so Workout's reference to it
/// can be laid out.
fn stored_project() -> tempfile::TempDir {
    let dir = model_project();
    write_file(dir.path(), EXERCISE_REPO, "pub trait ExerciseRepo {}\n");
    dir
}

/// The project with `from` replaced by `to` in Workout's file.
fn with_workout_changed(from: &str, to: &str) -> tempfile::TempDir {
    let dir = stored_project();
    assert!(WORKOUT_RS.contains(from), "{from}");
    write_file(dir.path(), WORKOUT_PATH, &WORKOUT_RS.replacen(from, to, 1));
    dir
}

/// The tables of the named root, with the changes and the other records given.
fn layout_with(
    root: &Path,
    name: &str,
    changes: &str,
    other: &OtherTables,
) -> Result<TableLayout, LayoutStop> {
    let wired = wired_at(root);
    let conventions = project_model_conventions(root).unwrap().unwrap();
    let tables = project_tables(root).unwrap();
    let found = find_aggregates(&wired.view, &wired.shapes, &conventions, &tables).unwrap();
    let aggregate = found.named(name).expect("the aggregate is read");
    let kinds = tables.rows(&conventions.kinds.table).unwrap();
    let table_conventions = conventions
        .tables
        .as_ref()
        .expect("model.toml has [tables]");
    let changes = TableChanges::read(changes).unwrap();
    TableLayout::propose(aggregate, table_conventions, kinds, &changes, other)
}

fn layout(root: &Path, name: &str, changes: &str) -> TableLayout {
    layout_with(root, name, changes, &OtherTables::default()).unwrap()
}

fn screen(layout: &TableLayout) -> String {
    tables_text(layout).join("\n")
}

fn stop(root: &Path, name: &str, changes: &str) -> String {
    match layout_with(root, name, changes, &OtherTables::default()) {
        Ok(found) => panic!("laid out:\n{}", screen(&found)),
        Err(stop) => layout_stop_text(&stop, "persistence"),
    }
}

fn table<'v>(datum: &'v Value, name: &str) -> &'v Value {
    datum["tables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|table| table["name"] == name)
        .unwrap_or_else(|| panic!("no table {name} in {datum:#}"))
}

fn column_names(table: &Value) -> Vec<String> {
    table["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|column| column["name"].as_str().unwrap().to_string())
        .collect()
}

fn column<'v>(table: &'v Value, name: &str) -> &'v Value {
    table["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|column| column["name"] == name)
        .unwrap_or_else(|| panic!("no column {name} in {table:#}"))
}

#[test]
fn design_example_by_rule() {
    let dir = stored_project();
    assert_eq!(
        screen(&layout(dir.path(), "Workout", "")),
        "workouts   id ref, owner_id user → users, performed_on date, notes text optional
entries    id ref (surrogate), workout_id ref → workouts, position int, exercise_id ref → exercises
sets       id ref (surrogate), entry_id ref → entries, position int, reps int,
           weight_value float, weight_unit text
           weight: inline columns · default · not reviewed · alternative: own table"
    );
}

#[test]
fn the_screen_shows_the_kinds_column_shown_names() {
    let dir = stored_project();
    let toml = MODEL_TOML.replace(
        "value    = \"value\"",
        "value    = \"value\"\nshown    = \"sqlite\"",
    );
    write_file(dir.path(), ".sorcerer/spellbook/model.toml", &toml);
    let shown = screen(&layout(dir.path(), "Workout", ""));
    assert!(
        shown.starts_with(
            "workouts   id TEXT, owner_id INTEGER → users, performed_on TEXT, notes TEXT optional"
        ),
        "{shown}"
    );
    assert!(
        shown.contains("weight_value REAL, weight_unit TEXT"),
        "{shown}"
    );
}

#[test]
fn owned_value_inline_is_not_reviewed() {
    let dir = stored_project();
    let found = layout(dir.path(), "Workout", "");
    let weight = found
        .judgements
        .iter()
        .find(|point| point.address == "Workout.entries.sets.weight")
        .unwrap();
    assert_eq!(weight.choice, Judgement::Inline);
    assert_eq!(
        weight.status,
        RowStatus::NotReviewed {
            alternative: Judgement::Table
        }
    );
    let datum = found.json();
    let sets = table(&datum, "sets");
    assert_eq!(
        column(sets, "weight_value"),
        &json!({
            "name": "weight_value", "address": "Workout.entries.sets.weight.value",
            "kind": "float", "nullable": false, "role": "value", "field": "weight.value",
            "target": "", "target_column": "", "core": "f64", "refers_to": "", "under_variant": false,
            "within": "weight", "variant": "", "part": "value", "optional": false
        })
    );
    assert_eq!(column(sets, "weight_unit")["role"], "variant");
    assert_eq!(
        sets["inlined"],
        json!([{ "address": "Workout.entries.sets.weight", "field": "weight", "type": "Weight", "optional": false, "part": "weight",
                  "within": "", "variant": "", "nullable": false }])
    );
}

#[test]
fn owned_value_as_table() {
    let dir = stored_project();
    let found = layout(dir.path(), "Workout", "Workout.entries.sets.weight=table");
    assert_eq!(
        screen(&found),
        "workouts   id ref, owner_id user → users, performed_on date, notes text optional
entries    id ref (surrogate), workout_id ref → workouts, position int, exercise_id ref → exercises
sets       id ref (surrogate), entry_id ref → entries, position int, reps int
weights    id ref (surrogate), set_id ref → sets, value float, unit text
           weight: own table · chosen"
    );
    let datum = found.json();
    let weights = table(&datum, "weights");
    assert_eq!(weights["address"], "Workout.entries.sets.weight#table");
    assert_eq!(weights["many"], false);
    assert_eq!(weights["parent_column"], "set_id");
    assert_eq!(column_names(weights), ["id", "set_id", "value", "unit"]);

    let chosen = layout(dir.path(), "Workout", "Workout.entries.sets.weight=inline");
    assert!(
        screen(&chosen).ends_with("           weight: inline columns · chosen"),
        "{}",
        screen(&chosen)
    );
}

#[test]
fn optional_owned_value_inline_is_nullable() {
    let dir = with_workout_changed("    weight: Weight,\n", "    weight: Option<Weight>,\n");
    let found = layout(dir.path(), "Workout", "");
    assert!(
        screen(&found)
            .contains("           weight_value float optional, weight_unit text optional\n"),
        "{}",
        screen(&found)
    );
    let datum = found.json();
    assert_eq!(table(&datum, "sets")["inlined"][0]["optional"], true);
}

#[test]
fn a_value_reached_only_from_a_variant_is_inlined_into_it() {
    let dir = with_workout_changed(
        "    weight: Weight,\n}\n",
        "    weight: Weight,\n    load: Load,\n}\n\npub enum Load {\n    Bodyweight,\n    Added { plate: Plate },\n}\n\npub struct Plate {\n    kg: f64,\n    unit: Unit,\n}\n",
    );
    let found = layout(dir.path(), "Workout", "");
    let shown = screen(&found);
    assert!(
        shown.contains("load_added_plate_kg float optional, load_added_plate_unit text optional"),
        "{shown}"
    );
    assert!(
        shown.contains("load.Added.plate: inline columns · default · not reviewed"),
        "{shown}"
    );
    let datum = found.json();
    let sets = table(&datum, "sets");
    assert_eq!(
        sets["inlined"][2],
        json!({ "address": "Workout.entries.sets.load.Added.plate", "field": "load.Added.plate",
            "type": "Plate", "optional": false, "part": "plate", "within": "load",
            "variant": "Added", "nullable": true })
    );
    assert_eq!(
        column(sets, "load_added_plate_kg")["within"],
        "load.Added.plate"
    );
    assert_eq!(column(sets, "load_added_plate_kg")["under_variant"], true);
    assert_eq!(column(sets, "weight_value")["under_variant"], false);
}

#[test]
fn enum_with_data_inline_has_a_tag() {
    let dir = with_workout_changed(
        "    weight: Weight,\n}\n",
        "    weight: Weight,\n    load: Load,\n}\n\npub enum Load {\n    Bodyweight,\n    Added { kg: f64 },\n    Band(String),\n}\n",
    );
    let found = layout(dir.path(), "Workout", "");
    let shown = screen(&found);
    assert!(
        shown.contains(
            "           load_kind text, load_added_kg float optional, load_band_0 text optional\n           load: inline columns · default · not reviewed · alternative: own table"
        ),
        "{shown}"
    );
    let datum = found.json();
    let sets = table(&datum, "sets");
    assert_eq!(column(sets, "load_kind")["role"], "tag");
    assert_eq!(column(sets, "load_kind")["field"], "load");
    assert_eq!(column(sets, "load_added_kg")["field"], "load.Added.kg");
    assert_eq!(
        column(sets, "load_added_kg")["address"],
        "Workout.entries.sets.load.Added.kg"
    );

    let as_table = layout(dir.path(), "Workout", "Workout.entries.sets.load=table");
    assert!(
        screen(&as_table).contains(
            "loads      id ref (surrogate), set_id ref → sets, load_kind text, added_kg float optional, band_0 text optional"
        ),
        "{}",
        screen(&as_table)
    );
}

#[test]
fn simple_enum_is_a_variant_column() {
    let dir = with_workout_changed(
        "    notes: Option<String>,\n",
        "    notes: Option<String>,\n    feel: Unit,\n",
    );
    let found = layout(dir.path(), "Workout", "");
    assert!(
        screen(&found).starts_with(
            "workouts   id ref, owner_id user → users, performed_on date, notes text optional, feel text\n"
        ),
        "{}",
        screen(&found)
    );
    let datum = found.json();
    assert_eq!(column(table(&datum, "workouts"), "feel")["role"], "variant");
    assert!(
        found
            .judgements
            .iter()
            .all(|point| point.address != "Workout.feel"),
        "a simple enum is a rule, not a judgement"
    );
}

#[test]
fn list_of_plain_values_is_a_child_table() {
    let dir = with_workout_changed(
        "    notes: Option<String>,\n",
        "    notes: Option<String>,\n    tags: Vec<String>,\n",
    );
    let found = layout(dir.path(), "Workout", "");
    assert!(
        screen(&found).contains(
            "\nworkout_tags   id ref (surrogate), workout_id ref → workouts, position int, value text\n"
        ),
        "{}",
        screen(&found)
    );
    let datum = found.json();
    let tags = table(&datum, "workout_tags");
    assert_eq!(tags["type"], "");
    assert_eq!(tags["address"], "Workout.tags");
    assert_eq!(column(tags, "value")["address"], "Workout.tags#value");
    let names: Vec<&str> = datum["tables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|table| table["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["workouts", "workout_tags", "entries", "sets"]);
}

#[test]
fn child_with_its_own_id_keeps_it() {
    let dir = with_workout_changed(
        "pub struct Entry {\n    exercise: ExerciseId,\n",
        "pub struct Entry {\n    id: EntryId,\n    exercise: ExerciseId,\n",
    );
    let found = layout(dir.path(), "Workout", "");
    assert!(
        screen(&found).contains("\nentries    id ref, workout_id ref → workouts, position int,"),
        "{}",
        screen(&found)
    );
    let datum = found.json();
    let id = column(table(&datum, "entries"), "id");
    assert_eq!(id["role"], "id");
    assert_eq!(id["field"], "id");
    assert_eq!(id["address"], "Workout.entries#id");
    assert_eq!(column(table(&datum, "sets"), "id")["role"], "surrogate");
}

#[test]
fn children_carry_no_owner() {
    let dir = stored_project();
    let datum = layout(dir.path(), "Workout", "Workout.entries.sets.weight=table").json();
    let tables = datum["tables"].as_array().unwrap();
    assert_eq!(column(&tables[0], "owner_id")["role"], "owner");
    assert_eq!(column(&tables[0], "owner_id")["target"], "users");
    for child in &tables[1..] {
        for column in child["columns"].as_array().unwrap() {
            assert_ne!(column["role"], "owner", "{child:#}");
            assert!(!["owner_id", "user_id"].contains(&column["name"].as_str().unwrap()));
        }
    }
}

#[test]
fn shared_root_has_no_owner_column() {
    let dir = stored_project();
    let found = layout(dir.path(), "Exercise", "");
    assert_eq!(
        screen(&found),
        "exercises   id ref, name text, muscle_group text optional"
    );
    let datum = found.json();
    assert_eq!(datum["shared"], true);
    assert_eq!(datum["root_table"], "exercises");
}

#[test]
fn rename_keeps_addresses_and_follows_parents() {
    let dir = stored_project();
    let found = layout(
        dir.path(),
        "Workout",
        "Workout.entries=workout_entries,Workout.entries.sets.reps=repetitions",
    );
    let shown = screen(&found);
    assert!(
        shown.contains(
            "\nworkout_entries   id ref (surrogate), workout_id ref → workouts, position int, exercise_id ref → exercises\n                  table name: renamed\n"
        ),
        "{shown}"
    );
    assert!(
        shown.contains("entry_id ref → workout_entries, position int, repetitions int · renamed,"),
        "{shown}"
    );
    let datum = found.json();
    let entries = table(&datum, "workout_entries");
    assert_eq!(entries["address"], "Workout.entries");
    let sets = table(&datum, "sets");
    assert_eq!(sets["parent"], "workout_entries");
    assert_eq!(column(sets, "entry_id")["target"], "workout_entries");
    assert_eq!(
        column(sets, "repetitions")["address"],
        "Workout.entries.sets.reps"
    );
    assert_eq!(
        sets["path"][1],
        json!({ "name": "workout_entries", "parent_column": "workout_id", "position": "position" })
    );
}

#[test]
fn a_renamed_parent_column_is_what_the_datum_joins_on() {
    let dir = stored_project();
    let found = layout(
        dir.path(),
        "Workout",
        "Workout.entries#parent=workout_ref,Workout.entries.sets#parent=entry_ref,Workout.entries#position=seq",
    );
    let datum = found.json();
    let entries = table(&datum, "entries");
    assert_eq!(entries["parent_column"], "workout_ref");
    assert_eq!(entries["position"], "seq");
    let sets = table(&datum, "sets");
    assert_eq!(sets["parent_column"], "entry_ref");
    assert_eq!(sets["position"], "position");
    assert_eq!(
        sets["path"],
        json!([
            { "name": "workouts", "parent_column": "", "position": "" },
            { "name": "entries", "parent_column": "workout_ref", "position": "seq" },
        ])
    );
    assert_eq!(table(&datum, "workouts")["position"], "");
}

#[test]
fn a_column_says_the_reference_it_holds() {
    let dir = with_workout_changed(
        "    weight: Weight,\n}",
        "    weight: Weight,\n    load: Load,\n}\n\npub enum Load {\n    Bodyweight,\n    Assisted { by: ExerciseId },\n}",
    );
    let datum = layout(dir.path(), "Workout", "").json();
    let sets = table(&datum, "sets");
    let by = column(sets, "load_assisted_by_id");
    assert_eq!(by["role"], "reference");
    assert_eq!(by["target"], "exercises");
    assert_eq!(by["refers_to"], "Exercise");
    assert_eq!(by["core"], "ExerciseId");
    let entries = table(&datum, "entries");
    assert_eq!(column(entries, "exercise_id")["refers_to"], "Exercise");
    assert_eq!(column(sets, "reps")["refers_to"], "");
    assert_eq!(column(sets, "reps")["core"], "u32");
    assert_eq!(column(sets, "id")["core"], "");
}

#[test]
fn changes_from_the_record_say_so() {
    let dir = stored_project();
    let record =
        TableChanges::read("Workout.entries.sets.weight=table,Workout.entries=workout_entries")
            .unwrap()
            .from_the_record();
    let given = TableChanges::read("Workout.entries=log_entries").unwrap();
    let changes = given.over(&record);
    assert_eq!(
        changes.written(),
        "Workout.entries=log_entries,Workout.entries.sets.weight=table"
    );
    let wired_layout = {
        let root = dir.path();
        let wired = wired_at(root);
        let conventions = project_model_conventions(root).unwrap().unwrap();
        let tables = project_tables(root).unwrap();
        let found = find_aggregates(&wired.view, &wired.shapes, &conventions, &tables).unwrap();
        let kinds = tables.rows("kinds").unwrap();
        TableLayout::propose(
            found.named("Workout").unwrap(),
            conventions.tables.as_ref().unwrap(),
            kinds,
            &changes,
            &OtherTables::default(),
        )
        .unwrap()
    };
    let shown = screen(&wired_layout);
    assert!(
        shown.contains("           weight: own table · from the record"),
        "{shown}"
    );
    assert!(shown.contains("table name: renamed"), "{shown}");
}

#[test]
fn unknown_address_is_refused_with_the_rows() {
    let dir = stored_project();
    let why = stop(dir.path(), "Workout", "Workout.entries.sts=x");
    assert!(
        why.starts_with(
            "Workout.entries.sts: no row has this address; the rows are Workout, Workout#id, \
             Workout#owner, Workout.performed_on, Workout.notes, Workout.entries, "
        ),
        "{why}"
    );
    assert!(
        why.contains("Workout.entries.sets.weight, Workout.entries.sets.weight.value"),
        "{why}"
    );
}

#[test]
fn bad_choice_is_refused_with_the_choices() {
    let dir = stored_project();
    assert_eq!(
        stop(
            dir.path(),
            "Workout",
            "Workout.entries.sets.weight=sideways"
        ),
        "Workout.entries.sets.weight=sideways: weight is inline columns or its own table: write \
         inline or table"
    );
    assert_eq!(
        stop(dir.path(), "Workout", "Workout.entries=table"),
        "Workout.entries=table: only an owned value or an enum with data is inline or a table; \
         give a table a name"
    );
}

#[test]
fn a_judged_table_is_renamed_beside_its_choice() {
    let dir = stored_project();
    let found = layout(
        dir.path(),
        "Workout",
        "Workout.entries.sets.weight=table,Workout.entries.sets.weight#table=set_weights",
    );
    let shown = screen(&found);
    assert!(
        shown.ends_with(
            "set_weights   id ref (surrogate), set_id ref → sets, value float, unit text
              weight: own table · chosen
              table name: renamed"
        ),
        "{shown}"
    );
    let weights = found.table_at("Workout.entries.sets.weight#table").unwrap();
    assert_eq!(weights.status, RowStatus::Renamed);
    assert_eq!(
        found.proposed_name("Workout.entries.sets.weight#table"),
        "weights"
    );
    // the columns keep the field's path, so they read the same inline or in a table
    assert_eq!(
        weights.columns[2].address,
        "Workout.entries.sets.weight.value"
    );
    // a name at the judgement's own address is still a bad choice
    assert_eq!(
        stop(
            dir.path(),
            "Workout",
            "Workout.entries.sets.weight=set_weights"
        ),
        "Workout.entries.sets.weight=set_weights: weight is inline columns or its own table: \
         write inline or table"
    );
    // renaming the table while the value is inlined names no row
    let inlined = stop(
        dir.path(),
        "Workout",
        "Workout.entries.sets.weight#table=set_weights",
    );
    assert!(
        inlined.starts_with("Workout.entries.sets.weight#table: no row has this address"),
        "{inlined}"
    );
}

#[test]
fn duplicate_table_name_is_refused() {
    let dir = stored_project();
    assert_eq!(
        stop(dir.path(), "Workout", "Workout.entries=sets"),
        "Workout.entries=sets: Workout.entries.sets is already the table sets; a table name is \
         used once"
    );
    assert_eq!(
        stop(dir.path(), "Workout", "Workout.entries.sets.reps=entry_id"),
        "Workout.entries.sets.reps=entry_id: Workout.entries.sets#parent is already the column \
         entry_id of sets; a column name is used once in its table"
    );
    assert_eq!(
        stop(dir.path(), "Workout", "Workout.entries=WorkoutEntries"),
        "Workout.entries=WorkoutEntries: a name is snake (workout_entries)"
    );
}

fn exercise_record(root_table: &str) -> OtherTables {
    OtherTables::of(vec![OtherRecord {
        path: ".sorcerer/spellbook/records/exercises.exercise.toml".into(),
        root: "Exercise".into(),
        feature: "exercises".into(),
        tables: vec![root_table.into()],
        root_key: "id".into(),
    }])
}

#[test]
fn name_used_by_another_record_is_refused() {
    let dir = stored_project();
    let why = match layout_with(
        dir.path(),
        "Workout",
        "Workout.entries=exercises",
        &exercise_record("exercises"),
    ) {
        Ok(_) => panic!("laid out"),
        Err(stop) => layout_stop_text(&stop, "persistence"),
    };
    assert_eq!(
        why,
        "Workout.entries=exercises: exercises is a table of Exercise, in \
         .sorcerer/spellbook/records/exercises.exercise.toml"
    );
}

#[test]
fn reference_without_repository_stops() {
    let dir = model_project();
    assert_eq!(
        stop(dir.path(), "Workout", ""),
        "Workout.entries.exercise refers to Exercise, which has no repository yet: run \
         persistence for Exercise first"
    );
    let dir = model_project();
    std::fs::remove_file(dir.path().join("src/features/exercises/domain/exercise.rs")).unwrap();
    assert_eq!(
        stop(dir.path(), "Workout", ""),
        "Workout.entries.exercise refers to Exercise, which is not written yet: write Exercise \
         first"
    );
}

#[test]
fn reference_target_table_comes_from_its_record() {
    let dir = stored_project();
    let found = layout_with(
        dir.path(),
        "Workout",
        "",
        &exercise_record("catalogue_exercises"),
    )
    .unwrap();
    assert!(
        screen(&found).contains("exercise_id ref → catalogue_exercises\n"),
        "{}",
        screen(&found)
    );
}

#[test]
fn conventions_unknown_key_and_unknown_name_are_refused() {
    let unknown_key = MODEL_TOML.replace("position = \"position\"", "positon = \"position\"");
    assert_eq!(
        read_model_conventions(&unknown_key).unwrap_err(),
        "[tables] `positon` is not a key; did you mean `position`?"
    );
    let unknown_name = MODEL_TOML.replace("{= name|snake|plural =}", "{= colour =}");
    assert_eq!(
        read_model_conventions(&unknown_name).unwrap_err(),
        "[tables] table = \"{= colour =}\": `colour` is not a name here; table may use name"
    );
    let no_kind = MODEL_TOML
        .replace(", owner = \"user\"", "")
        .replace(", variant = \"text\"", "");
    assert_eq!(
        read_model_conventions(&no_kind).unwrap_err(),
        "[tables] kinds: variant is missing"
    );
}

#[test]
fn datum_lists_parents_first_with_paths() {
    let dir = stored_project();
    let datum = layout(dir.path(), "Workout", "Workout.entries.sets.weight=table").json();
    assert_eq!(datum["root_table"], "workouts");
    assert_eq!(datum["shared"], false);
    let tables = datum["tables"].as_array().unwrap();
    let names: Vec<&str> = tables.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["workouts", "entries", "sets", "weights"]);
    let sets = table(&datum, "sets");
    assert_eq!(sets["type"], "Set");
    assert_eq!(sets["parent"], "entries");
    assert_eq!(sets["parent_column"], "entry_id");
    assert_eq!(sets["many"], true);
    assert_eq!(sets["depth"], "2");
    assert_eq!(
        sets["path"],
        json!([
            { "name": "workouts", "parent_column": "", "position": "" },
            { "name": "entries", "parent_column": "workout_id", "position": "position" }
        ])
    );
    assert_eq!(column_names(sets), ["id", "entry_id", "position", "reps"]);
    assert_eq!(
        column(sets, "entry_id"),
        &json!({
            "name": "entry_id", "address": "Workout.entries.sets#parent", "kind": "ref",
            "nullable": false, "role": "parent", "field": "", "target": "entries",
            "target_column": "id", "core": "", "refers_to": "", "under_variant": false, "within": "", "variant": "",
            "part": "", "optional": false
        })
    );
    let root = &tables[0];
    assert_eq!(root["parent"], "");
    assert_eq!(root["path"], json!([]));
    assert_eq!(column(root, "id")["field"], "id");
    assert_eq!(column(root, "owner_id")["address"], "Workout#owner");
    assert_eq!(
        column(table(&datum, "entries"), "exercise_id")["role"],
        "reference"
    );
}

#[test]
fn rule_choices_come_from_the_conventions() {
    let dir = stored_project();
    let toml = MODEL_TOML
        .replace("judgement     = \"inline\"", "judgement     = \"table\"")
        .replace("owner_on      = \"root\"", "owner_on      = \"every\"")
        .replace("ordered_lists = true", "ordered_lists = false");
    write_file(dir.path(), ".sorcerer/spellbook/model.toml", &toml);
    let found = layout(dir.path(), "Workout", "");
    assert_eq!(
        screen(&found),
        "workouts   id ref, owner_id user → users, performed_on date, notes text optional
entries    id ref (surrogate), workout_id ref → workouts, owner_id user → users, exercise_id ref → exercises
sets       id ref (surrogate), entry_id ref → entries, owner_id user → users, reps int
weights    id ref (surrogate), set_id ref → sets, owner_id user → users, value float, unit text
           weight: own table · default · not reviewed · alternative: inline columns"
    );

    let refused = |from: &str, to: &str| {
        assert!(MODEL_TOML.contains(from), "{from}");
        read_model_conventions(&MODEL_TOML.replace(from, to)).unwrap_err()
    };
    assert_eq!(
        refused(
            "child_key     = \"surrogate\"",
            "child_key     = \"composite\""
        ),
        "[tables] child_key = \"composite\": write surrogate"
    );
    assert_eq!(
        refused("owner_on      = \"root\"\n", ""),
        "[tables] owner_on is missing: write root or every"
    );
    assert_eq!(
        refused("judgement     = \"inline\"", "judgement     = \"maybe\""),
        "[tables] judgement = \"maybe\": write inline or table"
    );
    assert_eq!(
        refused("ordered_lists = true", "ordered_lists = \"yes\""),
        "[tables] ordered_lists: write true or false"
    );
}

#[test]
fn every_naming_choice_comes_from_the_conventions() {
    let refused = |from: &str, to: &str| {
        assert!(MODEL_TOML.contains(from), "{from}");
        read_model_conventions(&MODEL_TOML.replace(from, to)).unwrap_err()
    };
    assert_eq!(
        refused(", owner = \"user\"", ""),
        "[tables] kinds: owner is missing"
    );
    assert_eq!(
        refused(", suffix = \"suffix\"", ""),
        "[tables] column = \"{= field =}{= suffix =}\" uses suffix: name the kinds table's suffix \
         column with kinds = { …, suffix = \"<column>\" }"
    );
    assert_eq!(
        refused("variant  = \"{= variant|snake =}_{= part =}\"\n", ""),
        "[tables] variant is missing"
    );
    assert_eq!(
        refused("names    = \"snake\"\n", ""),
        "[tables] names is missing: write the filter a name must already be in (snake, …)"
    );
    assert_eq!(
        refused("names    = \"snake\"", "names    = \"shouty\""),
        "[tables] names = \"shouty\": no filter of that name"
    );

    // the pack's own choices: variant columns, the own-table enum's tag, and renames
    let dir = with_workout_changed(
        "    weight: Weight,\n}",
        "    weight: Weight,\n    load: Load,\n}\n\npub enum Load {\n    Bodyweight,\n    Assisted { by: ExerciseId },\n}",
    );
    let toml = MODEL_TOML
        .replace(
            "variant  = \"{= variant|snake =}_{= part =}\"",
            "variant  = \"{= part =}_if_{= variant|snake =}\"",
        )
        .replace(
            "tag      = \"{= field|snake =}_kind\"",
            "tag      = \"{= field|kebab =}-kind\"",
        )
        .replace("names    = \"snake\"", "names    = \"kebab\"");
    write_file(dir.path(), ".sorcerer/spellbook/model.toml", &toml);
    let inline = layout(dir.path(), "Workout", "");
    let sets = inline.table_at("Workout.entries.sets").unwrap();
    let names: Vec<&str> = sets.columns.iter().map(|c| c.name.as_str()).collect();
    assert!(names.contains(&"load-kind"), "{names:?}");
    assert!(names.contains(&"load_by_id_if_assisted"), "{names:?}");
    let own = layout(dir.path(), "Workout", "Workout.entries.sets.load=table");
    let loads = own.table_at("Workout.entries.sets.load#table").unwrap();
    assert_eq!(loads.columns[2].name, "load-kind");
    let kebab = layout(dir.path(), "Workout", "Workout.entries=workout-entries");
    assert_eq!(kebab.tables[1].name, "workout-entries");
    assert_eq!(
        stop(dir.path(), "Workout", "Workout.entries=workout_entries"),
        "Workout.entries=workout_entries: a name is kebab (workout-entries)"
    );
}

#[test]
fn the_layout_schema_has_every_part_of_the_datum() {
    use spellbook::domain::layout_schema::LAYOUT;
    use spellbook::domain::model_schema::{Part, Schema};

    fn check(datum: &Value, schema: &Schema, place: &str) {
        let Value::Object(entries) = datum else {
            panic!("{place} is not a record")
        };
        let written: Vec<&str> = entries.keys().map(String::as_str).collect();
        assert_eq!(written, schema.part_names(), "{place}");
        for (name, part) in schema.parts {
            if let Part::List(inner) = part {
                for item in entries[*name].as_array().unwrap() {
                    check(item, inner, &format!("{place}.{name}"));
                }
            }
        }
    }
    let dir = with_workout_changed("    weight: Weight,\n", "    weight: Option<Weight>,\n");
    check(&layout(dir.path(), "Workout", "").json(), &LAYOUT, "tables");
}

// ---- a tables input: resolved, bound for templates, and recorded by the plan ----

const RECORD_PATH: &str = ".sorcerer/spellbook/records/workouts.workout.toml";
const STOW_OUTPUT: &str = "stow/workouts/workout.txt";

fn planned(rig: &PlanRig, tables: Option<&str>) -> spellbook::domain::plan::Plan {
    let mut inputs = vec![("root", "Workout")];
    inputs.extend(tables.map(|changes| ("tables", changes)));
    rig.plan("stow", &inputs)
        .unwrap_or_else(|stop| panic!("{}", spellbook::domain::plan::plan_stop_text(&stop)))
}

fn planned_file<'p>(plan: &'p spellbook::domain::plan::Plan, path: &str) -> &'p str {
    &plan
        .files
        .iter()
        .find(|file| file.path == path)
        .unwrap_or_else(|| panic!("no {path} in {:?}", plan.files))
        .text
}

fn stow_plan_stop(rig: &PlanRig, tables: &str) -> String {
    match rig.plan("stow", &[("root", "Workout"), ("tables", tables)]) {
        Ok(plan) => panic!("planned {:?}", plan.files),
        Err(stop) => spellbook::domain::plan::plan_stop_text(&stop),
    }
}

fn stow_load_problem(root: &Path) -> String {
    let problem = spellbook::adapters::generator_dir::generators_in(&vendored_project(root))
        .into_iter()
        .find_map(Result::err)
        .expect("a generator is refused");
    format!("{}: {}", problem.file, problem.why)
}

fn record_on_disk(root: &Path) -> spellbook::domain::aggregate_record::AggregateRecord {
    let text = std::fs::read_to_string(root.join(RECORD_PATH)).unwrap();
    spellbook::domain::aggregate_record::AggregateRecord::read(&text).unwrap()
}

#[test]
fn tables_input_binds_the_layout() {
    let dir = model_project_with_stow();
    let rig = PlanRig::new(dir.path());
    let plan = planned(&rig, None);
    assert_eq!(
        planned_file(&plan, STOW_OUTPUT),
        "workouts: id TEXT owner_id INTEGER performed_on TEXT notes TEXT
entries: id TEXT workout_id TEXT position INTEGER exercise_id TEXT
sets: id TEXT entry_id TEXT position INTEGER reps INTEGER weight_value REAL weight_unit TEXT
"
    );
    assert_eq!(plan.inputs["tables"], "");
}

#[test]
fn a_root_input_offers_its_feature_to_paths() {
    let dir = model_project_with_stow();
    let rig = PlanRig::new(dir.path());
    assert_eq!(planned(&rig, None).files[0].path, STOW_OUTPUT);
}

#[test]
fn tables_input_takes_changes_from_the_command_line() {
    let dir = model_project_with_stow();
    let rig = PlanRig::new(dir.path());
    let plan = planned(&rig, Some("Workout.entries.sets.weight=table"));
    let output = planned_file(&plan, STOW_OUTPUT);
    assert!(
        output.contains("\nweights: id TEXT set_id TEXT value REAL unit TEXT\n"),
        "{output}"
    );
    assert!(!output.contains("weight_value"), "{output}");
    assert_eq!(plan.inputs["tables"], "Workout.entries.sets.weight=table");
    assert!(
        planned_file(&plan, RECORD_PATH)
            .contains("address = \"Workout.entries.sets.weight#table\""),
        "{}",
        planned_file(&plan, RECORD_PATH)
    );
    assert!(
        planned_file(&plan, RECORD_PATH)
            .contains("changes = [\"Workout.entries.sets.weight=table\"]"),
        "{}",
        planned_file(&plan, RECORD_PATH)
    );
}

#[test]
fn plan_writes_the_record() {
    use spellbook::domain::plan::FileStatus;

    let dir = model_project_with_stow();
    let rig = PlanRig::new(dir.path());
    let plan = planned(&rig, None);
    let record = plan.files.last().unwrap();
    assert_eq!(record.path, RECORD_PATH);
    assert_eq!(record.status, FileStatus::New);
    assert_eq!(record.record_of.as_deref(), Some("Workout"));
    assert!(
        record
            .text
            .starts_with("# Written by spellbook when a step runs for Workout."),
        "{}",
        record.text
    );

    let applied = rig.apply(plan);
    assert_eq!(applied.refused, None);
    let written = record_on_disk(dir.path());
    assert_eq!(written.root, "Workout");
    assert_eq!(written.feature, "workouts");
    assert_eq!(written.steps["stow"].files, [STOW_OUTPUT]);
    assert_eq!(written.steps["stow"].at, "2026-11-22T12:00:00+00:00");
    let tables: Vec<&str> = written
        .tables
        .as_ref()
        .unwrap()
        .layout
        .iter()
        .map(|table| table.name.as_str())
        .collect();
    assert_eq!(tables, ["workouts", "entries", "sets"]);
    assert!(written.shape.lines.contains(&"Set.reps: u32".to_string()));
}

#[test]
fn record_seeds_the_next_proposal() {
    use spellbook::domain::plan::FileStatus;

    let dir = model_project_with_stow();
    let rig = PlanRig::new(dir.path());
    rig.apply(planned(&rig, Some("Workout.entries.sets.weight=table")));
    std::fs::remove_file(dir.path().join(STOW_OUTPUT)).unwrap();

    let again = planned(&rig, None);
    assert!(planned_file(&again, STOW_OUTPUT).contains("\nweights:"));
    // Same step, same clock, same tables: the record is as it was.
    assert_eq!(again.files.last().unwrap().status, FileStatus::Unchanged);
    let kept = record_on_disk(dir.path());
    assert_eq!(
        kept.tables.unwrap().changes,
        ["Workout.entries.sets.weight=table"]
    );

    let given_wins = planned(&rig, Some("Workout.entries.sets.weight=inline"));
    assert!(planned_file(&given_wins, STOW_OUTPUT).contains("weight_value"));
}

#[test]
fn a_record_rename_whose_row_is_gone_is_dropped_not_a_stop() {
    let dir = model_project_with_stow();
    let rig = PlanRig::new(dir.path());
    rig.apply(planned(
        &rig,
        Some("Workout.entries.sets.weight=table,Workout.entries.sets.weight#table=set_weights"),
    ));
    std::fs::remove_file(dir.path().join(STOW_OUTPUT)).unwrap();

    let inline = planned(&rig, Some("Workout.entries.sets.weight=inline"));
    let output = planned_file(&inline, STOW_OUTPUT);
    assert!(output.contains("weight_value"), "{output}");
    assert!(!output.contains("set_weights"), "{output}");
    let record = planned_file(&inline, RECORD_PATH);
    assert!(
        record.contains("changes = [\"Workout.entries.sets.weight=inline\"]"),
        "{record}"
    );
}

#[test]
fn a_rerun_that_skips_its_files_keeps_what_the_step_created() {
    let dir = model_project_with_stow();
    let skipping = STOW_TOML.replace(
        "template = \"stow.txt.dt\"",
        "template = \"stow.txt.dt\"\non_exists = \"skip\"",
    );
    write_generator(dir.path(), "stow", &skipping, &[("stow.txt.dt", STOW_TXT)]);
    let rig = PlanRig::new(dir.path());
    rig.apply(planned(&rig, None));
    rig.apply(planned(&rig, Some("Workout.notes=remarks")));
    assert_eq!(
        record_on_disk(dir.path()).steps["stow"].files,
        [STOW_OUTPUT]
    );
}

#[test]
fn a_used_step_over_the_same_root_keeps_its_entry() {
    let dir = model_project_with_stow();
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", PEEK_TXT)]);
    let outer = r#"name     = "Outer"
language = "rust"

[inputs.root]
type   = "enum"
one_of = "roots"
label  = "Root"
help   = "The aggregate to read"

[inputs.other]
type   = "enum"
one_of = "roots"
label  = "Other"
help   = "Another aggregate"

[[uses]]
generator = "peek"
with      = { root = "{= root =}" }
"#;
    write_generator(dir.path(), "outer", outer, &[]);
    let rig = PlanRig::new(dir.path());
    let plan = rig
        .plan("outer", &[("root", "Workout"), ("other", "Workout")])
        .unwrap();
    let records: Vec<&str> = plan
        .files
        .iter()
        .filter(|file| file.path == RECORD_PATH)
        .map(|file| file.text.as_str())
        .collect();
    assert_eq!(records.len(), 1, "{records:?}");
    let record = spellbook::domain::aggregate_record::AggregateRecord::read(records[0]).unwrap();
    let steps: Vec<&String> = record.steps.keys().collect();
    assert_eq!(steps, ["outer", "peek"]);
    assert_eq!(record.steps["peek"].files, ["peek/workout.txt"]);
}

#[test]
fn a_record_left_behind_by_a_moved_feature_holds_no_tables() {
    let dir = model_project_with_stow();
    let rig = PlanRig::new(dir.path());
    rig.apply(planned(&rig, None));
    std::fs::rename(
        dir.path().join("src/features/workouts"),
        dir.path().join("src/features/training"),
    )
    .unwrap();

    let rig = PlanRig::new(dir.path());
    let plan = planned(&rig, None);
    assert!(
        planned_file(&plan, "stow/training/workout.txt").starts_with("workouts:"),
        "{:?}",
        plan.files
    );
}

#[test]
fn stale_record_is_not_a_seed() {
    let dir = model_project_with_stow();
    let rig = PlanRig::new(dir.path());
    rig.apply(planned(&rig, Some("Workout.entries.sets.weight=table")));
    std::fs::remove_file(dir.path().join(STOW_OUTPUT)).unwrap();
    write_file(
        dir.path(),
        WORKOUT_PATH,
        &WORKOUT_RS.replacen(
            "    weight: Weight,\n}",
            "    weight: Weight,\n    rpe: u32,\n}",
            1,
        ),
    );

    let again = planned(&rig, None);
    let output = planned_file(&again, STOW_OUTPUT);
    assert!(!output.contains("weights:"), "{output}");
    assert!(output.contains("weight_value"), "{output}");
    let record = planned_file(&again, RECORD_PATH);
    assert!(record.contains("\"Set.rpe: u32\""), "{record}");
    assert!(
        !record.contains("Workout.entries.sets.weight=table"),
        "{record}"
    );
}

#[test]
fn another_root_step_leaves_the_tables_with_their_own_shape() {
    let dir = model_project_with_stow();
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", PEEK_TXT)]);
    let rig = PlanRig::new(dir.path());
    rig.apply(planned(&rig, Some("Workout.notes=remarks")));
    std::fs::remove_file(dir.path().join(STOW_OUTPUT)).unwrap();
    write_file(
        dir.path(),
        WORKOUT_PATH,
        &WORKOUT_RS.replace("    notes: Option<String>,\n", ""),
    );

    let peeked = rig.apply(rig.plan("peek", &[("root", "Workout")]).unwrap());
    assert_eq!(peeked.refused, None);
    // The tables stay with the shape they were approved for, so the record is stale for them.
    let record = record_on_disk(dir.path());
    assert!(record.tables.is_some());
    assert!(
        record
            .shape
            .lines
            .contains(&"Workout.notes: Option<String>".to_string()),
        "{record:?}"
    );
    assert!(record.steps.contains_key("stow") && record.steps.contains_key("peek"));

    let again = planned(&rig, None);
    assert!(!planned_file(&again, STOW_OUTPUT).contains("remarks"));
}

#[test]
fn broken_record_stops_the_plan_and_is_left_as_it_is() {
    let dir = model_project_with_stow();
    let broken =
        "root = \"Workout\"\nfeature = \"workouts\"\ncolour = \"red\"\n[shape]\nlines = []\n";
    write_file(dir.path(), RECORD_PATH, broken);
    let rig = PlanRig::new(dir.path());
    let stop = stow_plan_stop(&rig, "");
    assert!(
        stop.starts_with(&format!("{RECORD_PATH}: unknown field `colour`")),
        "{stop}"
    );
    assert!(
        stop.ends_with(
            ": fix it or delete it (a step rewrites the record whole, and would lose what it \
             says of the other steps)"
        ),
        "{stop}"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join(RECORD_PATH)).unwrap(),
        broken
    );
    assert!(!dir.path().join(STOW_OUTPUT).exists());

    // the tables are still proposed (the form and `spellbook tables` show them)
    let tables = layout(dir.path(), "Workout", "");
    assert_eq!(tables.tables.len(), 3);
}

#[test]
fn a_record_through_a_link_is_refused() {
    let dir = model_project_with_stow();
    let elsewhere = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".sorcerer/spellbook")).unwrap();
    sorcerer_core::adapters::platform::paths::link_to(
        elsewhere.path(),
        &dir.path().join(".sorcerer/spellbook/records"),
    )
    .unwrap();
    let rig = PlanRig::new(dir.path());
    let applied = rig.apply(planned(&rig, None));
    let (path, why) = applied.refused.expect("the record is refused");
    assert_eq!(path, RECORD_PATH);
    assert_eq!(why, spellbook::ports::workspace::WriteRefused::Fenced);
    assert!(
        std::fs::read_dir(elsewhere.path())
            .unwrap()
            .next()
            .is_none()
    );
}

#[test]
fn a_record_under_the_persons_not_evidence_is_refused() {
    let dir = model_project_with_stow();
    write_file(
        dir.path(),
        ".sorcerer/config.toml",
        "[model]\nnot_evidence = [\".sorcerer/spellbook/records\"]\n",
    );
    let rig = PlanRig::new(dir.path());
    let applied = rig.apply(planned(&rig, None));
    let (path, why) = applied.refused.expect("the record is refused");
    assert_eq!(path, RECORD_PATH);
    assert_eq!(why, spellbook::ports::workspace::WriteRefused::Fenced);
    assert!(!dir.path().join(RECORD_PATH).exists());
    // refused before anything was written: the step is not half applied
    assert!(!dir.path().join(STOW_OUTPUT).exists());
    assert!(applied.written.is_empty(), "{:?}", applied.written);
}

#[test]
fn a_changed_record_waits_for_the_new_files() {
    let dir = model_project_with_stow();
    let rig = PlanRig::new(dir.path());
    rig.apply(planned(&rig, None));
    std::fs::remove_file(dir.path().join(STOW_OUTPUT)).unwrap();
    let before = std::fs::read_to_string(dir.path().join(RECORD_PATH)).unwrap();

    let plan = planned(&rig, Some("Workout.notes=remarks"));
    write_file(dir.path(), STOW_OUTPUT, "appeared after the plan\n");
    let applied = rig.apply(plan);

    assert_eq!(
        applied.refused.map(|(path, _)| path).as_deref(),
        Some(STOW_OUTPUT)
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join(RECORD_PATH)).unwrap(),
        before
    );
}

#[test]
fn reference_without_repository_stops_the_plan() {
    let dir = model_project_with_stow();
    std::fs::remove_file(dir.path().join(EXERCISE_REPO_PATH)).unwrap();
    let rig = PlanRig::new(dir.path());
    assert_eq!(
        stow_plan_stop(&rig, ""),
        "Workout.entries.exercise refers to Exercise, which has no repository yet: run stow for \
         Exercise first"
    );
    assert!(!dir.path().join(RECORD_PATH).exists());
}

#[test]
fn a_change_that_names_no_row_stops_the_plan() {
    let dir = model_project_with_stow();
    let rig = PlanRig::new(dir.path());
    let stop = stow_plan_stop(&rig, "Workout.entries.sts=table");
    assert!(
        stop.starts_with("Workout.entries.sts: no row has this address; the rows are Workout, "),
        "{stop}"
    );
}

#[test]
fn tables_input_without_a_root_input_is_refused_at_load() {
    let dir = model_project();
    let toml = STOW_TOML.replace("of    = \"root\"", "of    = \"aggregate\"");
    write_generator(dir.path(), "stow", &toml, &[("stow.txt.dt", STOW_TXT)]);
    assert_eq!(
        stow_load_problem(dir.path()),
        "generator.toml: [inputs.tables] of = \"aggregate\": no root input of that name comes \
         before it (a tables input lays out the aggregate a root input names)"
    );

    let toml = STOW_TOML.replace(
        "type  = \"tables\"\n",
        "type  = \"tables\"\noptional = true\n",
    );
    write_generator(dir.path(), "stow", &toml, &[("stow.txt.dt", STOW_TXT)]);
    assert_eq!(
        stow_load_problem(dir.path()),
        "generator.toml: [inputs.tables] cannot be optional: a template always reads its tables"
    );
}

#[test]
fn model_toml_without_tables_section_is_refused_for_a_tables_input() {
    let dir = model_project_with_stow();
    let without = MODEL_TOML.split("\n[tables]").next().unwrap().to_string() + "\n";
    write_file(dir.path(), ".sorcerer/spellbook/model.toml", &without);
    assert_eq!(
        stow_load_problem(dir.path()),
        "generator.toml: [inputs.tables] lays out tables, and model.toml has no [tables] (the \
         conventions that name tables and columns)"
    );
}

#[test]
fn template_path_outside_the_layout_schema_is_refused() {
    let dir = model_project_with_stow();
    let template = "{= for t in tables.tables =}\n{= t.colour =}{= end =}\n";
    write_generator(dir.path(), "stow", STOW_TOML, &[("stow.txt.dt", template)]);
    assert_eq!(
        stow_load_problem(dir.path()),
        "templates/stow.txt.dt: `t.colour` (line 2): a table of `tables` has address, columns, \
         depth, field, inlined, key, many, name, optional, parent, parent_column, part, path, \
         position, type, variant, within"
    );

    let template = "{= for t in tables.tables =}{= for c in t.columns =}{= kinds[c.name].sqlite =}{= end =}{= end =}\n";
    write_generator(dir.path(), "stow", STOW_TOML, &[("stow.txt.dt", template)]);
    assert_eq!(
        stow_load_problem(dir.path()),
        "templates/stow.txt.dt: `{= kinds[c.name].sqlite =}` (line 1): `c.name` is not a kind; \
         look up the `kind` of a field or a column (`f.kind`, `c.kind`)"
    );
}

#[test]
fn every_field_not_understood_is_reported_at_once() {
    let dir = with_workout_changed("performed_on: time::Date", "a: NaiveDate");
    let path = dir.path().join(WORKOUT_PATH);
    let text = std::fs::read_to_string(&path).unwrap();
    let text = text.replacen("notes: Option<String>", "b: Chrono", 1);
    std::fs::write(&path, text).unwrap();

    let layout = layout_with(dir.path(), "Workout", "", &OtherTables::default());
    let Err(LayoutStop::NotUnderstood { fields }) = layout else {
        panic!("not a NotUnderstood stop");
    };
    let addresses: Vec<&str> = fields.iter().map(|(address, _)| address.as_str()).collect();
    assert_eq!(addresses, ["Workout.a", "Workout.b"]);

    let text = layout_stop_text(&LayoutStop::NotUnderstood { fields }, "persistence");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "the model has 2 fields it cannot read:");
    assert!(
        lines[1].starts_with("  Workout.a: NaiveDate is not a kind"),
        "{text}"
    );
    assert!(
        lines[2].starts_with("  Workout.b: Chrono is not a kind"),
        "{text}"
    );
}

#[test]
fn one_field_not_understood_keeps_the_one_line_form() {
    let dir = with_workout_changed("performed_on: time::Date", "performed_on: NaiveDate");
    let text = stop(dir.path(), "Workout", "");
    assert!(
        text.starts_with("Workout.performed_on: NaiveDate is not a kind"),
        "{text}"
    );
    assert!(!text.contains('\n'), "{text}");
}

#[test]
fn a_field_not_understood_is_named_by_its_reading_not_by_a_private_field_of_that_name() {
    let dir = with_workout_changed("    exercise: ExerciseId,", "    notes: NaiveDate,");
    write_file(
        dir.path(),
        ".sorcerer/spellbook/model.toml",
        &MODEL_TOML.replace(
            "edit        = \"edit\"\n",
            "edit        = \"edit\"\nfields      = \"public\"\n",
        ),
    );
    let text = stop(dir.path(), "Workout", "");
    assert!(
        text.starts_with("Workout.entries.notes: NaiveDate is not a kind"),
        "{text}"
    );
}

// ---- facts about the layout, the kinds its columns use, and a table picked by name ----

fn kinds_of(datum: &Value) -> Vec<String> {
    datum["used_kinds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|used| used["kind"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn tables_used_kinds_include_the_rule_columns() {
    let dir = stored_project();
    let datum = layout(dir.path(), "Workout", "").json();
    // ref: the ids and the parent columns; user: the owner's; int: a position (and reps)
    assert_eq!(
        kinds_of(&datum),
        ["date", "float", "int", "ref", "text", "user"]
    );
}

const TAG_PATH: &str = "src/features/tags/domain/tag.rs";
const TAG_RS: &str = r#"crate::id_newtype!(TagId);

pub struct Tag {
    id: TagId,
    label: String,
}

impl Tag {
    pub(crate) fn from_parts(id: TagId, label: String) -> Self {
        Tag { id, label }
    }
}
"#;

#[test]
fn layout_facts() {
    let dir = stored_project();
    write_file(dir.path(), TAG_PATH, TAG_RS);
    let workout = layout(dir.path(), "Workout", "").json();
    assert_eq!(workout["has_parts"], true);
    assert_eq!(workout["has_lists"], true);
    assert_eq!(table(&workout, "workouts")["key"]["name"], "id");
    assert_eq!(table(&workout, "workouts")["key"]["role"], "id");
    assert_eq!(table(&workout, "sets")["key"]["name"], "id");

    let tag = layout(dir.path(), "Tag", "").json();
    assert_eq!(tag["has_parts"], false);
    assert_eq!(tag["has_lists"], false);
    assert_eq!(table(&tag, "tags")["key"]["name"], "id");

    let weight_table = layout(dir.path(), "Workout", "Workout.entries.sets.weight=table").json();
    assert_eq!(weight_table["has_parts"], true);
}

/// The stow generator's file with this template, for Workout.
fn stowed_with(template: &str) -> Result<String, String> {
    let dir = model_project_with_stow();
    write_generator(dir.path(), "stow", STOW_TOML, &[("stow.txt.dt", template)]);
    let rig = PlanRig::new(dir.path());
    match rig.plan("stow", &[("root", "Workout")]) {
        Ok(plan) => Ok(planned_file(&plan, STOW_OUTPUT).to_string()),
        Err(stop) => Err(spellbook::domain::plan::plan_stop_text(&stop)),
    }
}

#[test]
fn a_list_item_by_name() {
    let template = "{= for t in tables.tables =}{= if t.parent =}{= t.name =}:{= tables.tables[t.parent].type =} {= end =}{= end =}\n";
    assert_eq!(
        stowed_with(template),
        Ok("entries:Workout sets:Entry \n".to_string())
    );
    let deeper = "{= for t in tables.tables =}{= if t.parent =}{= tables.tables[t.parent].key.name =} {= end =}{= end =}\n";
    assert_eq!(stowed_with(deeper), Ok("id id \n".to_string()));
}

#[test]
fn a_list_item_by_name_needs_items_with_names() {
    let dir = model_project_with_stow();
    let template = "{= for t in tables.tables =}\n{= t.inlined[t.name].field =}\n{= end =}\n";
    write_generator(dir.path(), "stow", STOW_TOML, &[("stow.txt.dt", template)]);
    assert_eq!(
        stow_load_problem(dir.path()),
        "templates/stow.txt.dt: `t.inlined[t.name]` (line 2): an inlined value of `tables` has \
         no name to pick it by; walk `t.inlined` with `{= for … in t.inlined =}`"
    );
}

#[test]
fn a_missing_name_stops_the_plan() {
    let template = "{= for t in tables.tables =}\n{= tables.tables[t.type].name =}\n{= end =}\n";
    let stop = stowed_with(template).unwrap_err();
    assert!(
        stop.contains(
            "`tables.tables[Workout]` (line 2): no item named Workout (the items are workouts, \
             entries, sets)"
        ),
        "{stop}"
    );
}

// ---- the facts a full mapping between a root and its rows reads ----

/// Workout's `Set` holding every shape a mapping meets: a value inlined, an optional one, an
/// enum with data (one variant's field optional), lists of plain values (a simple enum's
/// variants and numbers), and an optional value holding another value.
fn every_shape_project() -> tempfile::TempDir {
    with_workout_changed(
        "    weight: Weight,\n}\n",
        "    weight: Weight,
    spare: Option<Weight>,
    load: Load,
    units: Vec<Unit>,
    counts: Vec<u32>,
    extra: Option<Extra>,
}

pub enum Load {
    Bodyweight,
    Added { kg: f64 },
    Assisted { by: f64, note: Option<String> },
}

pub struct Extra {
    note: String,
    inner: Weight,
    backup: Option<Weight>,
}
",
    )
}

fn column_at<'v>(table: &'v Value, address: &str) -> &'v Value {
    table["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|column| column["address"] == address)
        .unwrap_or_else(|| panic!("no column at {address} in {table:#}"))
}

fn inlined_at<'v>(table: &'v Value, field: &str) -> &'v Value {
    table["inlined"]
        .as_array()
        .unwrap()
        .iter()
        .find(|inlined| inlined["field"] == field)
        .unwrap_or_else(|| panic!("no inlined value {field} in {table:#}"))
}

/// A column's `within`, `variant`, `part` and `optional`, in that order.
fn place_of(column: &Value) -> [Value; 4] {
    [
        column["within"].clone(),
        column["variant"].clone(),
        column["part"].clone(),
        column["optional"].clone(),
    ]
}

const SETS: &str = "Workout.entries.sets";

#[test]
fn a_column_says_the_field_it_holds_by_its_own_name() {
    let dir = every_shape_project();
    let datum = layout(dir.path(), "Workout", "").json();
    let sets = table(&datum, "sets");
    let reps = column_at(sets, &format!("{SETS}.reps"));
    assert_eq!(
        place_of(reps),
        [json!(""), json!(""), json!("reps"), json!(false)]
    );
    let id = column_at(sets, &format!("{SETS}#id"));
    assert_eq!(
        place_of(id),
        [json!(""), json!(""), json!(""), json!(false)]
    );
    let notes = column_at(table(&datum, "workouts"), "Workout.notes");
    assert_eq!(notes["part"], "notes");
    assert_eq!(notes["optional"], true);
    assert_eq!(table(&datum, "workouts")["key"]["part"], "id");
}

#[test]
fn a_column_of_an_inlined_value_says_which_value_holds_it() {
    let dir = every_shape_project();
    let datum = layout(dir.path(), "Workout", "").json();
    let sets = table(&datum, "sets");
    let value = column_at(sets, &format!("{SETS}.weight.value"));
    assert_eq!(
        place_of(value),
        [json!("weight"), json!(""), json!("value"), json!(false)]
    );
    let spare = column_at(sets, &format!("{SETS}.spare.unit"));
    // the column may be empty because `spare` may be, but the field `unit` itself is not optional
    assert_eq!(spare["nullable"], true);
    assert_eq!(
        place_of(spare),
        [json!("spare"), json!(""), json!("unit"), json!(false)]
    );
    assert_eq!(
        inlined_at(sets, "spare"),
        &json!({ "address": "Workout.entries.sets.spare", "field": "spare", "type": "Weight", "optional": true, "part": "spare",
                 "within": "", "variant": "", "nullable": true })
    );
    assert_eq!(inlined_at(sets, "weight")["nullable"], false);
}

#[test]
fn a_column_of_an_enum_with_data_says_its_variant() {
    let dir = every_shape_project();
    let datum = layout(dir.path(), "Workout", "").json();
    let sets = table(&datum, "sets");
    let tag = column_at(sets, &format!("{SETS}.load#tag"));
    assert_eq!(
        place_of(tag),
        [json!("load"), json!(""), json!(""), json!(false)]
    );
    let kg = column_at(sets, &format!("{SETS}.load.Added.kg"));
    assert_eq!(kg["nullable"], true);
    assert_eq!(
        place_of(kg),
        [json!("load"), json!("Added"), json!("kg"), json!(false)]
    );
    let note = column_at(sets, &format!("{SETS}.load.Assisted.note"));
    assert_eq!(
        place_of(note),
        [json!("load"), json!("Assisted"), json!("note"), json!(true)]
    );
    assert_eq!(inlined_at(sets, "load")["nullable"], false);

    let own = layout(dir.path(), "Workout", "Workout.entries.sets.load=table").json();
    let loads = table(&own, "loads");
    let kg = column_at(loads, &format!("{SETS}.load.Added.kg"));
    assert_eq!(
        place_of(kg),
        [json!(""), json!("Added"), json!("kg"), json!(false)]
    );
}

#[test]
fn a_nested_inlined_value_says_the_value_around_it() {
    let dir = every_shape_project();
    let datum = layout(dir.path(), "Workout", "").json();
    let sets = table(&datum, "sets");
    assert_eq!(
        inlined_at(sets, "extra.inner"),
        &json!({ "address": "Workout.entries.sets.extra.inner", "field": "extra.inner", "type": "Weight", "optional": false, "part": "inner",
                 "within": "extra", "variant": "", "nullable": true })
    );
    assert_eq!(inlined_at(sets, "extra")["within"], "");
    let inner = column_at(sets, &format!("{SETS}.extra.inner.value"));
    assert_eq!(
        place_of(inner),
        [
            json!("extra.inner"),
            json!(""),
            json!("value"),
            json!(false)
        ]
    );
    let note = column_at(sets, &format!("{SETS}.extra.note"));
    assert_eq!(
        place_of(note),
        [json!("extra"), json!(""), json!("note"), json!(false)]
    );
}

#[test]
fn a_list_of_plain_values_says_its_field_and_item_type() {
    let dir = every_shape_project();
    let datum = layout(dir.path(), "Workout", "").json();
    let units = table(&datum, "set_units");
    assert_eq!(units["field"], "units");
    assert_eq!(units["part"], "units");
    assert_eq!(units["optional"], false);
    assert_eq!(column(units, "value")["core"], "Unit");
    assert_eq!(column(units, "value")["role"], "variant");
    let counts = table(&datum, "set_counts");
    assert_eq!(counts["field"], "counts");
    assert_eq!(column(counts, "value")["core"], "u32");
    assert_eq!(column(counts, "value")["role"], "value");
}

#[test]
fn a_table_says_the_field_of_its_parent_it_holds() {
    let dir = every_shape_project();
    let datum = layout(dir.path(), "Workout", "Workout.entries.sets.spare=table").json();
    let workouts = table(&datum, "workouts");
    assert_eq!(
        [&workouts["field"], &workouts["part"], &workouts["optional"]],
        [&json!(""), &json!(""), &json!(false)]
    );
    let sets = table(&datum, "sets");
    assert_eq!(
        [&sets["field"], &sets["optional"]],
        [&json!("sets"), &json!(false)]
    );
    let spare = datum["tables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|table| table["address"] == "Workout.entries.sets.spare#table")
        .unwrap();
    assert_eq!(
        [
            &spare["field"],
            &spare["within"],
            &spare["variant"],
            &spare["part"],
            &spare["optional"]
        ],
        [
            &json!("spare"),
            &json!(""),
            &json!(""),
            &json!("spare"),
            &json!(true)
        ]
    );
}

#[test]
fn a_template_matches_columns_to_their_inlined_value() {
    let template = "{= for t in tables.tables =}{= for p in t.inlined =}{= p.field =}:{= for c in t.columns =}{= if c.within == p.field =} {= c.part =}{= end =}{= end =}{= end =}{= end =}\n";
    assert_eq!(
        stowed_with(template),
        Ok("weight: value unit\n".to_string())
    );
}

// ---- a presence column for an optional value kept inline ----

/// The every-shape project with the pack's `present` rule and its kind.
fn presence_project() -> tempfile::TempDir {
    let dir = every_shape_project();
    write_file(
        dir.path(),
        ".sorcerer/spellbook/model.toml",
        &with_presence_rule(MODEL_TOML),
    );
    dir
}

fn with_presence_rule(toml: &str) -> String {
    toml.replace(
        "value    = \"value\"\n",
        "value    = \"value\"\npresent  = \"{= field =}_present\"\n",
    )
    .replace(
        "owner = \"user\" }",
        "owner = \"user\", presence = \"bool\" }",
    )
}

#[test]
fn an_optional_value_kept_inline_has_a_presence_column() {
    let dir = presence_project();
    let found = layout(dir.path(), "Workout", "");
    let datum = found.json();
    let sets = table(&datum, "sets");
    let spare = column_at(sets, &format!("{SETS}.spare#presence"));
    assert_eq!(spare["name"], "spare_present");
    assert_eq!(spare["role"], "presence");
    assert_eq!(spare["kind"], "bool");
    assert_eq!(spare["nullable"], false);
    assert_eq!(spare["field"], "spare");
    assert_eq!(
        place_of(spare),
        [json!("spare"), json!(""), json!(""), json!(false)]
    );
    assert!(
        screen(&found).contains("spare_present bool, spare_value float optional"),
        "{}",
        screen(&found)
    );
    // inside an optional value, the presence column may itself be empty
    let backup = column_at(sets, &format!("{SETS}.extra.backup#presence"));
    assert_eq!(backup["name"], "extra_backup_present");
    assert_eq!(backup["nullable"], true);
    assert_eq!(backup["within"], "extra.backup");
    assert_eq!(
        column_at(sets, &format!("{SETS}.extra#presence"))["nullable"],
        false
    );
}

#[test]
fn a_value_that_is_always_there_or_an_enum_has_no_presence_column() {
    let dir = presence_project();
    let datum = layout(dir.path(), "Workout", "").json();
    let presence: Vec<&str> = table(&datum, "sets")["columns"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|column| column["role"] == "presence")
        .map(|column| column["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        presence,
        ["spare_present", "extra_present", "extra_backup_present"]
    );

    let own = layout(dir.path(), "Workout", "Workout.entries.sets.spare=table").json();
    assert!(own.to_string().contains("extra_present"));
    assert!(!own.to_string().contains("spare_present"));
}

#[test]
fn a_pack_without_the_present_rule_gets_no_presence_column() {
    let dir = every_shape_project();
    let datum = layout(dir.path(), "Workout", "").json();
    assert!(!datum.to_string().contains("\"presence\""), "{datum:#}");
}

#[test]
fn a_presence_column_is_renamed_like_any_other() {
    let dir = presence_project();
    let found = layout(
        dir.path(),
        "Workout",
        "Workout.entries.sets.spare#presence=has_spare",
    );
    let datum = found.json();
    assert_eq!(
        column_at(table(&datum, "sets"), &format!("{SETS}.spare#presence"))["name"],
        "has_spare"
    );
}

#[test]
fn the_present_rule_needs_its_kind() {
    let toml = with_presence_rule(MODEL_TOML);
    assert_eq!(
        read_model_conventions(&toml.replace(", presence = \"bool\"", "")).unwrap_err(),
        "[tables] present needs its kind: write kinds = { …, presence = \"…\" }"
    );
    assert_eq!(
        read_model_conventions(&toml.replace("present  = \"{= field =}_present\"\n", ""))
            .unwrap_err(),
        "[tables] kinds: presence needs the present rule: write present = \"…\""
    );
    assert_eq!(
        read_model_conventions(&toml.replace("{= field =}_present", "{= part =}_present"))
            .unwrap_err(),
        "[tables] present = \"{= part =}_present\": `part` is not a name here; present may use field"
    );
}
