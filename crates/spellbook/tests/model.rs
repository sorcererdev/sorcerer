//! The domain model read from plain Rust by the pack's `model.toml`: a root, its owned types, its
//! references, its owner and its changing methods, or why a file is not an aggregate.

mod support;

use std::path::Path;

use serde_json::{Value, json};
use spellbook::adapters::generator_dir::{
    generators_in, project_model_conventions, project_tables,
};
use spellbook::domain::aggregate::{Aggregate, NotAnAggregate};
use spellbook::domain::aggregate_text::{not_an_aggregate_text, read_back_text};
use spellbook::usecases::find_aggregates::{
    FoundAggregates, NameStop, find_aggregates, root_in_file,
};
use support::*;

fn found_in(root: &Path) -> FoundAggregates {
    let wired = wired_at(root);
    let conventions = project_model_conventions(root)
        .unwrap()
        .expect("the project has a model.toml");
    let tables = project_tables(root).unwrap();
    find_aggregates(&wired.view, &wired.shapes, &conventions, &tables).unwrap()
}

/// The aggregate named so in a project holding the given file (beside the fixture's).
fn read_with(path: &str, text: &str, name: &str) -> Value {
    let dir = model_project();
    write_file(dir.path(), path, text);
    let found = found_in(dir.path());
    found.named(name).expect("the aggregate is read").json()
}

/// Why the file at the path is not an aggregate, in a project holding it.
fn why_not(path: &str, text: &str) -> String {
    let dir = model_project();
    write_file(dir.path(), path, text);
    let found = found_in(dir.path());
    match found.at_path(Path::new(path)) {
        Ok(aggregate) => panic!("{path} read as {}", aggregate.name),
        Err(why) => not_an_aggregate_text(&why),
    }
}

fn names(list: &Value) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|item| item["name"].as_str().unwrap().to_string())
        .collect()
}

fn type_of<'v>(model: &'v Value, name: &str) -> &'v Value {
    model["types"]
        .as_array()
        .unwrap()
        .iter()
        .find(|found| found["name"] == name)
        .unwrap_or_else(|| panic!("no type {name} in {model:#}"))
}

fn field_of<'v>(model: &'v Value, type_name: &str, field: &str) -> &'v Value {
    type_of(model, type_name)["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|found| found["name"] == field)
        .unwrap_or_else(|| panic!("no field {type_name}.{field}"))
}

fn problems(model: &Value) -> Vec<String> {
    model["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|problem| {
            format!(
                "{}.{}: {}",
                problem["type"].as_str().unwrap(),
                problem["field"].as_str().unwrap(),
                problem["why"].as_str().unwrap()
            )
        })
        .collect()
}

const WORKOUT_PATH: &str = "src/features/workouts/domain/workout.rs";

#[test]
fn reads_the_design_example() {
    let dir = model_project();
    let found = found_in(dir.path());
    let model = found.named("Workout").unwrap().json();

    assert_eq!(model["name"], "Workout");
    assert_eq!(model["feature"], "workouts");
    assert_eq!(model["file"], WORKOUT_PATH);
    assert_eq!(model["id"], "WorkoutId");
    assert_eq!(model["owner"], "owner");
    assert_eq!(model["shared"], false);
    assert_eq!(names(&model["values"]), ["performed_on", "notes"]);
    assert_eq!(field_of(&model, "Workout", "performed_on")["kind"], "date");
    assert_eq!(field_of(&model, "Workout", "notes")["kind"], "text");
    assert_eq!(field_of(&model, "Workout", "notes")["optional"], true);
    assert_eq!(field_of(&model, "Workout", "id")["role"], "id");

    assert_eq!(
        names(&model["types"]),
        ["Workout", "Entry", "Set", "Weight", "Unit"]
    );
    let entry = type_of(&model, "Entry");
    assert_eq!(entry["parent"], "Workout");
    assert_eq!(entry["parent_field"], "entries");
    assert_eq!(entry["many"], true);
    assert_eq!(entry["depth"], "1");
    let weight = type_of(&model, "Weight");
    assert_eq!(weight["parent"], "Set");
    assert_eq!(weight["many"], false);
    assert_eq!(weight["depth"], "3");
    let unit = type_of(&model, "Unit");
    assert_eq!(unit["form"], "enum");
    assert_eq!(names(&unit["variants"]), ["Kg", "Lb"]);
    assert_eq!(names(&model["owns"]), ["entries"]);
    assert_eq!(field_of(&model, "Set", "reps")["kind"], "int");

    let references = model["all_references"].as_array().unwrap();
    assert_eq!(references.len(), 1);
    assert_eq!(references[0]["name"], "exercise");
    assert_eq!(references[0]["in"], "Entry");
    assert_eq!(references[0]["target"], "Exercise");
    assert_eq!(references[0]["target_feature"], "exercises");
    assert_eq!(references[0]["written"], true);
    assert_eq!(references[0]["stored"], false);

    assert_eq!(names(&model["methods"]), ["add_entry", "log_set", "edit"]);
    let log_set = &model["methods"][1];
    assert_eq!(log_set["receiver"], "changes");
    assert_eq!(names(&log_set["params"]), ["entry", "reps", "weight"]);
    assert_eq!(
        log_set["params"][0]["role"], "position",
        "usize is Rust's position"
    );
    assert_eq!(log_set["params"][0]["kind"], "");
    assert_eq!(log_set["params"][2]["role"], "owned");
    assert_eq!(log_set["error"], "WorkoutError");
    assert!(problems(&model).is_empty(), "{:?}", problems(&model));
}

#[test]
fn a_stored_reference_is_marked_stored() {
    let dir = model_project();
    write_file(
        dir.path(),
        "src/features/exercises/ports/exercise_repo.rs",
        "pub trait ExerciseRepo {}\n",
    );
    let model = found_in(dir.path()).named("Workout").unwrap().json();
    assert_eq!(model["all_references"][0]["stored"], true);
}

/// Workout with each set's load an enum, one of whose variants holds a reference.
const ASSISTED_SET: (&str, &str) = (
    "    weight: Weight,\n}",
    "    weight: Weight,\n    load: Load,\n}\n\npub enum Load {\n    Bodyweight,\n    Assisted { by: ExerciseId },\n}",
);

#[test]
fn a_reference_inside_an_enum_variant_is_listed_with_its_variant() {
    let dir = model_project();
    write_file(
        dir.path(),
        "src/features/workouts/domain/workout.rs",
        &WORKOUT_RS.replacen(ASSISTED_SET.0, ASSISTED_SET.1, 1),
    );
    let model = found_in(dir.path()).named("Workout").unwrap().json();
    let references = model["all_references"].as_array().unwrap();
    assert_eq!(references.len(), 2, "{references:?}");
    assert_eq!(references[0]["variant"], "");
    let by = &references[1];
    assert_eq!(by["name"], "by");
    assert_eq!(by["in"], "Load");
    assert_eq!(by["variant"], "Assisted");
    assert_eq!(by["address"], "Load.Assisted.by");
    assert_eq!(by["core"], "ExerciseId");
    assert_eq!(by["target"], "Exercise");
}

#[test]
fn shared_root_has_no_owner() {
    let dir = model_project();
    let model = found_in(dir.path()).named("Exercise").unwrap().json();
    assert_eq!(model["owner"], "");
    assert_eq!(model["shared"], true);
    assert_eq!(names(&model["values"]), ["name", "muscle_group"]);
    assert_eq!(names(&model["methods"]), ["rename"]);
}

#[test]
fn kind_by_last_segment_and_accepts() {
    let model = read_with(
        "src/features/runs/domain/run.rs",
        r#"pub struct Run {
    id: RunId,
    on: Date,
    at: chrono::Date,
    laps: usize,
    distance: f32,
    done: bool,
}

impl Run {
    pub fn from_parts() -> Self { todo!() }
}
"#,
        "Run",
    );
    let kinds: Vec<(String, String)> = model["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|field| {
            (
                field["name"].as_str().unwrap().to_string(),
                field["kind"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    let expected = [
        ("on", "date"),
        ("at", "date"),
        ("laps", "int"),
        ("distance", "float"),
        ("done", "bool"),
    ]
    .map(|(name, kind)| (name.to_string(), kind.to_string()));
    assert_eq!(kinds, expected);
    assert_eq!(field_of(&model, "Run", "at")["type"], "chrono::Date");
    assert_eq!(field_of(&model, "Run", "at")["core"], "Date");
}

#[test]
fn owner_beats_reference() {
    let dir = model_project();
    let model = found_in(dir.path()).named("Workout").unwrap().json();
    let owner = field_of(&model, "Workout", "owner");
    assert_eq!(owner["role"], "owner");
    assert_eq!(owner["target"], "");
    assert!(names(&model["references"]).is_empty());
}

#[test]
fn option_and_vec_wrap_owned_types_and_references() {
    let model = read_with(
        "src/features/plans/domain/plan.rs",
        r#"pub struct Plan {
    id: PlanId,
    best: Option<Entry>,
    entries: Vec<Entry>,
    coach: Option<CoachId>,
}

pub struct Entry { reps: u32 }

impl Plan { pub fn from_parts() -> Self { todo!() } }
impl Entry { pub fn from_parts() -> Self { todo!() } }
"#,
        "Plan",
    );
    let best = field_of(&model, "Plan", "best");
    assert_eq!(
        (
            best["role"].clone(),
            best["optional"].clone(),
            best["many"].clone()
        ),
        (json!("owned"), json!(true), json!(false))
    );
    let entries = field_of(&model, "Plan", "entries");
    assert_eq!(
        (entries["role"].clone(), entries["many"].clone()),
        (json!("owned"), json!(true))
    );
    let coach = field_of(&model, "Plan", "coach");
    assert_eq!(
        (
            coach["role"].clone(),
            coach["optional"].clone(),
            coach["target"].clone()
        ),
        (json!("reference"), json!(true), json!("Coach"))
    );
    assert_eq!(names(&model["types"]), ["Plan", "Entry"]);
    assert!(problems(&model).is_empty(), "{:?}", problems(&model));
}

#[test]
fn option_vec_is_not_understood_with_its_fix() {
    let model = read_with(
        "src/features/plans/domain/plan.rs",
        r#"pub struct Plan { id: PlanId, entries: Option<Vec<Entry>> }

pub struct Entry { reps: u32 }

impl Plan { pub fn from_parts() -> Self { todo!() } }
"#,
        "Plan",
    );
    assert_eq!(field_of(&model, "Plan", "entries")["role"], "unknown");
    assert_eq!(
        problems(&model),
        ["Plan.entries: write Vec<Entry>: an empty list already says there are none"]
    );
}

#[test]
fn vec_of_references_is_not_understood() {
    let model = read_with(
        "src/features/plans/domain/plan.rs",
        r#"pub struct Plan { id: PlanId, exercises: Vec<ExerciseId> }

impl Plan { pub fn from_parts() -> Self { todo!() } }
"#,
        "Plan",
    );
    assert_eq!(
        problems(&model),
        [
            "Plan.exercises: a list of references needs an owned type: Vec<Entry> with entry.exercise"
        ]
    );
}

#[test]
fn generic_root_is_not_an_aggregate() {
    assert_eq!(
        why_not(
            "src/features/plans/domain/plan.rs",
            "pub struct Plan<T> { id: PlanId, extra: T }\n"
        ),
        "Plan is generic: a root cannot have generic parameters, since what they are cannot be read"
    );
}

#[test]
fn generic_field_is_not_understood() {
    let model = read_with(
        "src/features/plans/domain/plan.rs",
        r#"pub struct Plan {
    id: PlanId,
    tags: HashMap<String, Tag>,
    entries: Vec<Option<Entry>>,
}

pub struct Entry { reps: u32 }

impl Plan {
    pub fn from_parts() -> Self { todo!() }
    pub fn add<E: Into<Entry>>(&mut self, e: E) {}
}

impl<T> Plan {
    pub fn never_read(&mut self) {}
}
"#,
        "Plan",
    );
    assert_eq!(
        problems(&model),
        [
            "Plan.tags: HashMap<String, Tag> has generic arguments that cannot be read",
            "Plan.entries: only one wrapper is read: write Vec<Entry> or Option<Entry>",
            "Plan.add: the parameter e: E is not understood",
        ]
    );
    assert_eq!(names(&model["methods"]), ["add"]);
    assert_eq!(model["methods"][0]["params"][0]["role"], "unknown");
}

#[test]
fn type_inside_a_module_is_not_owned() {
    let model = read_with(
        "src/features/plans/domain/plan.rs",
        r#"pub struct Plan { id: PlanId, entries: Vec<parts::Entry> }

impl Plan { pub fn from_parts() -> Self { todo!() } }

mod parts {
    pub struct Entry { reps: u32 }
}

#[cfg(test)]
mod tests {
    struct Fake { x: u32 }
}
"#,
        "Plan",
    );
    assert_eq!(names(&model["types"]), ["Plan"]);
    assert_eq!(
        problems(&model),
        ["Plan.entries: Entry is defined inside a module: move it to the top of the file"]
    );
}

#[test]
fn two_roots_in_one_file_is_not_an_aggregate() {
    let path = WORKOUT_PATH;
    let text = format!("{WORKOUT_RS}\npub struct Plan {{ id: PlanId }}\n");
    assert_eq!(
        why_not(path, &text),
        "holds two roots, Workout and Plan: keep one aggregate per file"
    );
    let dir = model_project();
    write_file(dir.path(), path, &text);
    let found = found_in(dir.path());
    assert!(found.named("Workout").is_err());
    assert!(
        found
            .choices()
            .iter()
            .all(|choice| choice.value != "Workout")
    );
    // Compared as paths, not text: Windows writes the separators as `\`.
    let not: Vec<std::path::PathBuf> = found
        .not_aggregates()
        .into_iter()
        .map(|(file, _)| file.to_path_buf())
        .collect();
    assert_eq!(not, [Path::new(path).to_path_buf()]);
}

#[test]
fn a_file_with_no_root_says_which_id_it_looked_for() {
    assert_eq!(
        why_not(
            "src/features/workouts/domain/workout_parts.rs",
            "pub struct Part { reps: u32 }\n"
        ),
        "no public struct has a field of its own id type (WorkoutPartsId for WorkoutParts)"
    );
}

#[test]
fn same_name_root_in_two_features_is_named_with_its_feature() {
    let dir = model_project();
    write_file(
        dir.path(),
        "src/features/catalog/domain/exercise.rs",
        "pub struct Exercise { id: ExerciseId }\n\nimpl Exercise { pub fn from_parts() -> Self { todo!() } }\n",
    );
    let found = found_in(dir.path());
    let values: Vec<(String, String)> = found
        .choices()
        .into_iter()
        .map(|choice| (choice.value, choice.label))
        .collect();
    let expected = [
        ("catalog::Exercise", "catalog · Exercise"),
        ("exercises::Exercise", "exercises · Exercise"),
        ("Workout", "workouts · Workout"),
    ]
    .map(|(value, label)| (value.to_string(), label.to_string()));
    assert_eq!(values, expected);

    match found.named("Exercise") {
        Err(NameStop::Ambiguous { spellings }) => {
            assert_eq!(spellings, ["catalog::Exercise", "exercises::Exercise"])
        }
        other => panic!("{:?}", other.map(|found| &found.name)),
    }
    assert_eq!(found.named("catalog::Exercise").unwrap().feature, "catalog");
    assert!(matches!(found.named("Nope"), Err(NameStop::Unknown { .. })));
}

#[test]
fn a_path_to_the_feature_settles_a_shared_name() {
    let dir = model_project();
    write_file(
        dir.path(),
        "src/features/catalog/domain/exercise.rs",
        "pub struct Exercise { id: ExerciseId }\n",
    );
    let text = WORKOUT_RS.replace(
        "    exercise: ExerciseId,",
        "    exercise: crate::features::exercises::domain::exercise::ExerciseId,",
    );
    write_file(dir.path(), WORKOUT_PATH, &text);
    let model = found_in(dir.path()).named("Workout").unwrap().json();
    assert_eq!(model["all_references"][0]["target_feature"], "exercises");
    assert!(problems(&model).is_empty(), "{:?}", problems(&model));
}

#[test]
fn same_owned_name_in_two_files_is_each_roots_own() {
    let dir = model_project();
    write_file(
        dir.path(),
        "src/features/routines/domain/routine.rs",
        r#"pub struct Routine { id: RoutineId, entries: Vec<Entry> }

pub struct Entry { note: String }

impl Routine { pub fn from_parts() -> Self { todo!() } }
impl Entry { pub fn from_parts() -> Self { todo!() } }
"#,
    );
    let found = found_in(dir.path());
    let routine = found.named("Routine").unwrap().json();
    assert_eq!(names(&type_of(&routine, "Entry")["fields"]), ["note"]);
    let workout = found.named("Workout").unwrap().json();
    assert_eq!(
        names(&type_of(&workout, "Entry")["fields"]),
        ["exercise", "sets"]
    );
}

#[test]
fn reference_to_a_type_not_yet_written() {
    let dir = model_project();
    std::fs::remove_file(dir.path().join("src/features/exercises/domain/exercise.rs")).unwrap();
    let found = found_in(dir.path());
    let workout = found.named("Workout").unwrap();
    let model = workout.json();
    let reference = &model["all_references"][0];
    assert_eq!(reference["written"], false);
    assert_eq!(reference["target_feature"], "");
    assert!(
        read_back_text(workout)
            .iter()
            .any(|line| line.ends_with("refers exercise → Exercise   (not written yet)")),
        "{:#?}",
        read_back_text(workout)
    );
    assert!(problems(&model).is_empty());
}

#[test]
fn missing_from_parts_is_flagged() {
    let text = WORKOUT_RS.replace(
        "impl Entry {\n    pub(crate) fn from_parts(exercise: ExerciseId, sets: Vec<Set>) -> Self {\n        Entry { exercise, sets }\n    }\n}\n",
        "",
    );
    let model = read_with(WORKOUT_PATH, &text, "Workout");
    assert_eq!(
        problems(&model),
        ["Entry.: Entry has no from_parts: generated code cannot rebuild it"]
    );
}

#[test]
fn read_back_text_matches_the_design_screen() {
    let dir = model_project();
    let found = found_in(dir.path());
    let workout: &Aggregate = found.named("Workout").unwrap();
    assert_eq!(
        read_back_text(workout),
        [
            "Root        Workout                 src/features/workouts/domain/workout.rs",
            "  fields    performed_on: time::Date, notes: Option<String>",
            "  owner     owner → User",
            "  constructor new(owner, performed_on, notes)",
            "  owns      entries: many Entry (ordered)",
            "              refers exercise → Exercise   (exercises · shared · not generated yet)",
            "              owns   sets: many Set (ordered)",
            "                fields reps: u32",
            "                owns   weight: Weight",
            "                  fields value: f64",
            "                  owns   unit: one of Kg, Lb",
            "  methods   add_entry(exercise) · refuses NoSuchEntry, BadReps",
            "            log_set(entry, reps, weight) · refuses NoSuchEntry, BadReps",
            "            edit(performed_on, notes) · used by update",
        ]
    );
    let exercise = found.named("Exercise").unwrap();
    assert_eq!(
        read_back_text(exercise),
        [
            "Root        Exercise                src/features/exercises/domain/exercise.rs",
            "  fields    name: String, muscle_group: Option<String>",
            "  owner     none (shared)",
            "  no constructor new: create is left out",
            "  methods   rename(name)",
        ]
    );
}

#[test]
fn model_toml_unknown_key_is_refused_with_file_and_key() {
    let dir = model_project();
    write_file(
        dir.path(),
        ".sorcerer/spellbook/model.toml",
        &MODEL_TOML.replace("roots     =", "rots      ="),
    );
    let why = project_model_conventions(dir.path()).unwrap_err();
    assert_eq!(
        why,
        "model.toml: `rots` is not a key; did you mean `roots`?"
    );

    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", PEEK_TXT)]);
    let problem = generators_in(&vendored_project(dir.path()))
        .into_iter()
        .next()
        .unwrap()
        .unwrap_err();
    assert_eq!(problem.file, "model.toml");
    assert_eq!(problem.why, "`rots` is not a key; did you mean `roots`?");
}

#[test]
fn model_toml_names_a_kinds_table_tables_toml_has() {
    let dir = model_project();
    write_file(
        dir.path(),
        ".sorcerer/spellbook/model.toml",
        &MODEL_TOML.replace("table = \"kinds\"", "table = \"sorts\""),
    );
    assert_eq!(
        project_model_conventions(dir.path()).unwrap_err(),
        "model.toml: kinds names the table `sorts`, which tables.toml does not have"
    );
}

#[test]
fn excluded_folders_are_not_roots() {
    let dir = model_project();
    let found = found_in(dir.path());
    assert!(matches!(found.named("User"), Err(NameStop::Unknown { .. })));
    let not: Vec<String> = found
        .not_aggregates()
        .into_iter()
        .map(|(file, _)| file.display().to_string())
        .collect();
    assert!(not.is_empty(), "{not:?}");
    let why = found
        .at_path(Path::new("src/features/accounts/domain/user.rs"))
        .unwrap_err();
    assert!(matches!(why, NotAnAggregate::Excluded { .. }));
    assert_eq!(
        not_an_aggregate_text(&why),
        "model.toml excludes it (\"src/features/accounts/**\")"
    );
    assert_eq!(
        not_an_aggregate_text(&found.at_path(Path::new("src/main.rs")).unwrap_err()),
        "it is not where aggregates live (model.toml roots = \"src/features/{feature}/domain/*.rs\")"
    );
}

#[test]
fn an_owned_type_that_holds_its_holder_is_a_problem() {
    let model = read_with(
        "src/features/plans/domain/plan.rs",
        r#"pub struct Plan { id: PlanId, steps: Vec<Step> }

pub struct Step { inner: Option<Plan> }

impl Plan { pub fn from_parts() -> Self { todo!() } }
impl Step { pub fn from_parts() -> Self { todo!() } }
"#,
        "Plan",
    );
    assert_eq!(names(&model["types"]), ["Plan", "Step"]);
    assert_eq!(
        problems(&model),
        ["Step.inner: Plan holds the type that holds it: an owned type cannot hold its owner"]
    );
}

/// A plan whose `Weight` is held both by a plain field (`spare`) and inside a variant
/// (`Load::Added`), the variant written first.
const PLAN_WITH_A_WEIGHT_TWICE: &str = r#"pub struct Plan { id: PlanId, load: Load, spare: Option<Weight> }

pub enum Load { Bodyweight, Added { weight: Weight } }

pub struct Weight { kg: f64 }

impl Plan { pub fn from_parts() -> Self { todo!() } }
impl Weight { pub fn from_parts() -> Self { todo!() } }
"#;

#[test]
fn a_plain_field_reaches_a_type_before_a_variant_does() {
    let dir = model_project();
    write_file(
        dir.path(),
        "src/features/plans/domain/plan.rs",
        PLAN_WITH_A_WEIGHT_TWICE,
    );
    let found = found_in(dir.path());
    let plan = found.named("Plan").unwrap();
    let model = plan.json();
    let weight = type_of(&model, "Weight");
    assert_eq!(weight["parent"], "Plan");
    assert_eq!(weight["parent_field"], "spare");
    assert_eq!(weight["optional"], true);
    assert_eq!(weight["depth"], "1");
    assert_eq!(
        read_back_text(plan)[4..],
        [
            "  owns      load: one of Bodyweight, Added(…)",
            "              owns   weight: Weight",
            "  owns      spare: optional Weight",
            "              fields kg: f64",
            "  methods   (none)",
        ]
    );
}

#[test]
fn a_type_reached_only_from_a_variant_is_drawn_under_it() {
    let only_in_the_variant = PLAN_WITH_A_WEIGHT_TWICE.replace(", spare: Option<Weight>", "");
    let dir = model_project();
    write_file(
        dir.path(),
        "src/features/plans/domain/plan.rs",
        &only_in_the_variant,
    );
    let found = found_in(dir.path());
    let plan = found.named("Plan").unwrap();
    let weight = type_of(&plan.json(), "Weight").clone();
    assert_eq!(weight["parent"], "Load");
    assert_eq!(weight["parent_field"], "weight");
    assert_eq!(weight["depth"], "2");
    assert_eq!(
        read_back_text(plan)[4..],
        [
            "  owns      load: one of Bodyweight, Added(…)",
            "              owns   weight: Weight",
            "                fields kg: f64",
            "  methods   (none)",
        ]
    );
}

#[test]
fn the_datum_drives_a_template_loop() {
    use sorcerer_core::domain::template_blocks::{Bindings, Expanded, expand, parse_body};

    let dir = model_project();
    let found = found_in(dir.path());
    let bindings = Bindings::default().with("root", found.named("Workout").unwrap().datum());
    let template = "{= for t in root.types =}{= t.name =}({= for f in t.fields =}{= f.name =}{= if not loop.last =} {= end =}{= end =}) {= end =}";
    let nodes = parse_body(template).unwrap();
    let written: String = expand(&nodes, &bindings, template)
        .unwrap()
        .into_iter()
        .map(|part| match part {
            Expanded::Text(text) => text,
            Expanded::Hole { .. } => unreachable!(),
        })
        .collect();
    assert_eq!(
        written,
        "Workout(id owner performed_on notes entries) Entry(exercise sets) Set(reps weight) Weight(value unit) Unit() "
    );
}

// ---- a root as an input: `one_of = "roots"`, its datum in templates ----

fn plan_stop(rig: &PlanRig, id: &str, inputs: &[(&str, &str)]) -> String {
    match rig.plan(id, inputs) {
        Ok(plan) => panic!("planned {:?}", plan.files),
        Err(stop) => spellbook::domain::plan::plan_stop_text(&stop),
    }
}

fn load_problem(root: &Path) -> String {
    let problem = generators_in(&vendored_project(root))
        .into_iter()
        .find_map(Result::err)
        .expect("a generator is refused");
    format!("{}: {}", problem.file, problem.why)
}

#[test]
fn root_input_offers_every_aggregate() {
    use spellbook::domain::inputs::Given;
    use spellbook::usecases::choices_for::{InputSources, choices_for};

    let dir = model_project_with_peek();
    write_file(dir.path(), TWO_ROOTS_PATH, TWO_ROOTS_RS);
    let rig = PlanRig::new(dir.path());
    let sources = InputSources::new(&rig.view, &rig.shapes, &rig.records);
    let choices = choices_for(&sources, &rig.generator("peek"), &Given::default(), "root");
    assert_eq!(choices.unwrap(), ["Exercise", "Workout"]);
}

#[test]
fn root_input_binds_the_datum_for_a_body_loop() {
    let dir = model_project_with_peek();
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("peek", &[("root", "Workout")]).unwrap();
    assert_eq!(plan.files[0].path, "peek/workout.txt");
    assert_eq!(plan.files[0].text, "workout: WorkoutEntrySetWeightUnit\n");
    assert_eq!(plan.inputs["root"], "Workout");
}

#[test]
fn ambiguous_root_stops_with_spellings() {
    let dir = model_project_with_peek();
    write_file(dir.path(), CATALOG_EXERCISE_PATH, CATALOG_EXERCISE_RS);
    let rig = PlanRig::new(dir.path());
    assert_eq!(
        plan_stop(&rig, "peek", &[("root", "Exercise")]),
        "\"Exercise\" is a root in catalog and exercises: write catalog::Exercise or exercises::Exercise."
    );
    let plan = rig.plan("peek", &[("root", "catalog::Exercise")]).unwrap();
    assert_eq!(plan.files[0].text, "exercise: Exercise\n");
}

#[test]
fn root_whose_file_has_two_roots_stops() {
    let dir = model_project_with_peek();
    write_file(dir.path(), TWO_ROOTS_PATH, TWO_ROOTS_RS);
    let rig = PlanRig::new(dir.path());
    assert_eq!(
        plan_stop(&rig, "peek", &[("root", "Plan")]),
        "root: src/features/plans/domain/plan.rs: holds two roots, Plan and \
         Routine: keep one aggregate per file"
    );
    assert_eq!(
        plan_stop(&rig, "peek", &[("root", "Nope")]),
        "root: no aggregate is named \"Nope\" (spellbook model lists them)"
    );
}

#[test]
fn template_path_outside_the_schema_is_refused_at_load() {
    let dir = model_project();
    let template =
        "{= for t in root.types =}\n{= for f in t.fields =}\n{= t.colour =}\n{= end =}{= end =}\n";
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", template)]);
    assert_eq!(
        load_problem(dir.path()),
        "templates/peek.txt.dt: `t.colour` (line 3): a type of `root` has depth, fields, form, id_path, \
         many, name, optional, owns, parent, parent_field, references, values, variants"
    );

    let template = "{= for f in root.name =}{= end =}\n";
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", template)]);
    assert_eq!(
        load_problem(dir.path()),
        "templates/peek.txt.dt: `{= for f in root.name =}` (line 1): `root.name` is not a list"
    );

    let template = "{= for t in root.types =}{= for f in t.fields =}{= f.kind =}{= f.target.name =}{= end =}{= end =}\n";
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", template)]);
    assert_eq!(
        load_problem(dir.path()),
        "templates/peek.txt.dt: `f.target.name` (line 1): `f.target` is text, it has no parts"
    );
}

#[test]
fn bare_root_in_a_body_is_refused_at_load() {
    let dir = model_project();
    write_generator(
        dir.path(),
        "peek",
        PEEK_TOML,
        &[("peek.txt.dt", "struct {= root =};\n")],
    );
    assert_eq!(
        load_problem(dir.path()),
        "templates/peek.txt.dt: `{= root =}` (line 1): write `root.name`: `root` is a model"
    );
}

#[test]
fn roots_without_model_toml_is_refused_at_load() {
    let dir = model_project_with_peek();
    std::fs::remove_file(dir.path().join(".sorcerer/spellbook/model.toml")).unwrap();
    assert_eq!(
        load_problem(dir.path()),
        "generator.toml: [inputs.root] one_of = \"roots\" reads the aggregates, and this project \
         has no .sorcerer/spellbook/model.toml: the pack declares where aggregates live"
    );
}

#[test]
fn a_query_named_roots_is_refused_at_load() {
    let dir = model_project();
    let toml = format!("{PEEK_TOML}\n[query.roots]\nglob = \"src/*.rs\"\nvalue = \"stem\"\n");
    write_generator(dir.path(), "peek", &toml, &[("peek.txt.dt", PEEK_TXT)]);
    assert_eq!(
        load_problem(dir.path()),
        "generator.toml: [query.roots]: `roots` is spellbook's own query (the aggregates \
         model.toml finds); name yours something else"
    );
}

#[test]
fn the_model_schema_has_every_part_of_the_datum() {
    use spellbook::domain::model_schema::{ROOT, Schema};

    fn check(datum: &Value, schema: &Schema, place: &str) {
        let Value::Object(entries) = datum else {
            panic!("{place} is not a record")
        };
        let written: Vec<&str> = entries.keys().map(String::as_str).collect();
        assert_eq!(written, schema.part_names(), "{place}");
        for (name, value) in entries {
            if let (Some(inner), Value::Array(items)) = (schema.list_of(name), value) {
                items
                    .iter()
                    .for_each(|item| check(item, inner, &format!("{place}.{name}")));
            }
            if let Some(inner) = schema.record_of(name) {
                check(value, inner, &format!("{place}.{name}"));
            }
        }
    }
    let dir = model_project();
    let found = found_in(dir.path());
    check(&found.named("Workout").unwrap().json(), &ROOT, "root");
}

// ---- children with their own ids, and id newtypes written as structs ----

#[test]
fn an_owned_child_with_its_own_id_is_not_a_second_root() {
    let text = WORKOUT_RS
        .replace(
            "pub struct Entry {\n    exercise",
            "pub struct Entry {\n    id: EntryId,\n    exercise",
        )
        .replace(
            "    pub fn total_sets",
            "    pub fn remove_entry(&mut self, entry: EntryId) {}\n\n    pub fn total_sets",
        )
        .replace(
            "crate::id_newtype!(WorkoutId);",
            "crate::id_newtype!(WorkoutId);\n\npub struct EntryId(u64);",
        );
    let model = read_with(WORKOUT_PATH, &text, "Workout");
    assert_eq!(
        names(&model["types"]),
        ["Workout", "Entry", "Set", "Weight", "Unit"]
    );
    assert_eq!(field_of(&model, "Entry", "id")["role"], "id");
    let remove = &model["methods"][3];
    assert_eq!(remove["name"], "remove_entry");
    assert_eq!(remove["params"][0]["role"], "reference");
    assert_eq!(
        remove["params"][0]["target_shared"], false,
        "a child of a root that is one person's is that person's too"
    );
    assert!(problems(&model).is_empty(), "{:?}", problems(&model));
}

#[test]
fn a_child_holding_the_root_id_newtype_refers_to_the_root() {
    let text = WORKOUT_RS
        .replace(
            "crate::id_newtype!(WorkoutId);",
            "pub struct WorkoutId(Uuid);",
        )
        .replace(
            "pub struct Entry {\n    exercise",
            "pub struct Entry {\n    workout: WorkoutId,\n    exercise",
        );
    let model = read_with(WORKOUT_PATH, &text, "Workout");
    assert_eq!(
        names(&model["types"]),
        ["Workout", "Entry", "Set", "Weight", "Unit"]
    );
    assert_eq!(field_of(&model, "Workout", "id")["role"], "id");
    let back = field_of(&model, "Entry", "workout");
    assert_eq!(back["role"], "reference");
    assert_eq!(back["target"], "Workout");
    assert_eq!(back["target_feature"], "workouts");
    assert!(problems(&model).is_empty(), "{:?}", problems(&model));
}

#[test]
fn a_qualified_root_writes_its_own_name_into_paths() {
    let dir = model_project_with_peek();
    write_file(dir.path(), CATALOG_EXERCISE_PATH, CATALOG_EXERCISE_RS);
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("peek", &[("root", "catalog::Exercise")]).unwrap();
    assert_eq!(plan.files[0].path, "peek/exercise.txt");
    assert_eq!(plan.inputs["root"], "catalog::Exercise");
}

#[test]
fn uses_passes_a_qualified_root_on_as_given() {
    let dir = model_project_with_peek();
    write_file(dir.path(), CATALOG_EXERCISE_PATH, CATALOG_EXERCISE_RS);
    let outer = r#"name     = "Outer"
language = "rust"

[inputs.root]
type   = "enum"
one_of = "roots"
label  = "Root"
help   = "The aggregate to read"

[[uses]]
generator = "peek"
with      = { root = "{= root =}" }
"#;
    write_generator(dir.path(), "outer", outer, &[]);
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("outer", &[("root", "catalog::Exercise")]).unwrap();
    assert_eq!(plan.files[0].path, "peek/exercise.txt");
}

#[test]
fn a_list_or_a_flag_written_as_text_is_refused_at_load() {
    let dir = model_project();
    let template = "{= root.types =}\n";
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", template)]);
    assert_eq!(
        load_problem(dir.path()),
        "templates/peek.txt.dt: `{= root.types =}` (line 1): `root.types` is a list; walk it \
         with `{= for … in root.types =}`"
    );

    let template = "{= for t in root.types =}{= t.many =}{= end =}\n";
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", template)]);
    assert_eq!(
        load_problem(dir.path()),
        "templates/peek.txt.dt: `{= t.many =}` (line 1): `t.many` is a flag; test it with \
         `{= if t.many =}`"
    );

    // tested, a list and a flag are fine
    let template = "{= if root.types =}{= for t in root.types =}{= if t.many =}many{= end =}{= end =}{= end =}\n";
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", template)]);
    assert!(
        generators_in(&vendored_project(dir.path()))
            .into_iter()
            .all(|loaded| loaded.is_ok())
    );
}

#[test]
fn an_import_settles_a_shared_reference_name() {
    let dir = model_project();
    write_file(dir.path(), CATALOG_EXERCISE_PATH, CATALOG_EXERCISE_RS);
    // the fixture imports exercises' ExerciseId
    let model = found_in(dir.path()).named("Workout").unwrap().json();
    assert_eq!(model["all_references"][0]["target_feature"], "exercises");
    assert!(problems(&model).is_empty(), "{:?}", problems(&model));

    let text = WORKOUT_RS.replace(
        "use crate::features::exercises::domain::exercise::ExerciseId;\n",
        "",
    );
    write_file(dir.path(), WORKOUT_PATH, &text);
    let model = found_in(dir.path()).named("Workout").unwrap().json();
    assert_eq!(
        problems(&model),
        [
            "Entry.exercise: Exercise is a root in catalog and exercises: import ExerciseId from \
             the one you mean, or write its path"
        ]
    );
}

#[test]
fn a_broken_model_toml_refuses_only_the_generators_that_read_roots() {
    let dir = model_project_with_peek();
    write_generator(
        dir.path(),
        "plain",
        "name = \"Plain\"\nlanguage = \"rust\"\n\n[inputs.name]\ntype = \"ident\"\nprompt = \"Name\"\n\n[[edits]]\ncreate = \"plain/{= name =}.txt\"\ntemplate = \"plain.txt.dt\"\n",
        &[("plain.txt.dt", "plain\n")],
    );
    write_file(
        dir.path(),
        ".sorcerer/spellbook/model.toml",
        &MODEL_TOML.replace("roots     =", "rots      ="),
    );
    let loaded = generators_in(&vendored_project(dir.path()));
    let refused: Vec<String> = loaded
        .iter()
        .filter_map(|loaded| loaded.as_ref().err())
        .map(|problem| format!("{} {}", problem.generator, problem.file))
        .collect();
    assert_eq!(refused, ["peek model.toml"]);
    assert!(loaded.iter().any(|loaded| {
        loaded
            .as_ref()
            .is_ok_and(|generator| generator.id == "plain")
    }));
}

#[test]
fn common_receiver_and_parameter_forms_are_read() {
    let text = WORKOUT_RS.replace(
        "    pub fn total_sets",
        "    pub fn rename2<'a>(&'a mut self, mut name: String) {}\n\n    \
         pub fn bump(self: &mut Self) {}\n\n    \
         pub fn retitle(&mut self, title: impl Into<String>) {}\n\n    \
         pub fn note(&mut self, text: &str) {}\n\n    \
         pub fn total_sets",
    );
    let model = read_with(WORKOUT_PATH, &text, "Workout");
    assert_eq!(
        names(&model["methods"]),
        [
            "add_entry",
            "log_set",
            "edit",
            "rename2",
            "bump",
            "retitle",
            "note"
        ]
    );
    assert_eq!(model["methods"][6]["params"][0]["kind"], "text");
    assert_eq!(names(&model["methods"][3]["params"]), ["name"]);
    assert_eq!(model["methods"][3]["params"][0]["kind"], "text");
    assert_eq!(model["methods"][4]["params"], json!([]));
    assert_eq!(
        problems(&model),
        ["Workout.retitle: the parameter title: impl Into<String> is not understood"]
    );
}

#[test]
fn one_root_name_twice_in_a_feature_is_not_read() {
    let dir = model_project();
    const V2: &str = "src/features/exercises/domain/exercise_v2.rs";
    write_file(dir.path(), V2, EXERCISE_RS);
    let found = found_in(dir.path());
    assert!(
        found
            .choices()
            .iter()
            .all(|choice| choice.value != "Exercise")
    );
    let why = |path: &str| match found.at_path(Path::new(path)) {
        Ok(aggregate) => panic!("{path} read as {}", aggregate.name),
        Err(why) => not_an_aggregate_text(&why),
    };
    assert_eq!(
        why(V2),
        "Exercise is also the root of src/features/exercises/domain/exercise.rs, in the same \
         feature: keep one"
    );
    assert_eq!(
        why("src/features/exercises/domain/exercise.rs"),
        format!("Exercise is also the root of {V2}, in the same feature: keep one")
    );
    assert!(
        found
            .why_root_is_not_read("Exercise")
            .is_some_and(|why| why.contains("in the same feature"))
    );
}

#[test]
fn a_reference_to_a_root_in_a_file_not_read_is_resolved() {
    let dir = model_project();
    write_file(dir.path(), TWO_ROOTS_PATH, TWO_ROOTS_RS);
    let text = WORKOUT_RS.replace(
        "    notes: Option<String>,\n",
        "    notes: Option<String>,\n    plan: PlanId,\n",
    );
    write_file(dir.path(), WORKOUT_PATH, &text);
    let found = found_in(dir.path());
    let workout = found.named("Workout").unwrap();
    let model = workout.json();
    let plan = field_of(&model, "Workout", "plan");
    assert_eq!(plan["target_feature"], "plans");
    assert_eq!(plan["written"], true);
    assert!(
        !read_back_text(workout)
            .iter()
            .any(|line| line.contains("Plan") && line.contains("not written yet")),
        "{:#?}",
        read_back_text(workout)
    );
}

#[test]
fn a_root_value_is_any_case_of_its_name() {
    let dir = model_project_with_peek();
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("peek", &[("root", "workout")]).unwrap();
    assert_eq!(plan.files[0].path, "peek/workout.txt");
    assert_eq!(plan.files[0].text, "workout: WorkoutEntrySetWeightUnit\n");
}

#[test]
fn must_exist_over_roots_takes_a_bare_name_shared_by_two_features() {
    let dir = model_project();
    write_file(dir.path(), CATALOG_EXERCISE_PATH, CATALOG_EXERCISE_RS);
    let links = r#"name     = "Links"
language = "rust"

[inputs.links]
type  = "list"
item  = "{target}"
label = "Links"

[inputs.links.parts.target]
label      = "Root"
must_exist = { query = "roots", made_by = "aggregate" }

[[edits]]
create   = "links.txt"
template = "links.txt.dt"
"#;
    write_generator(dir.path(), "links", links, &[("links.txt.dt", "links\n")]);
    let rig = PlanRig::new(dir.path());
    assert!(rig.plan("links", &[("links", "exercise,workout")]).is_ok());
    assert_eq!(
        plan_stop(&rig, "links", &[("links", "nope")]),
        "\"nope\" does not exist yet: make it first with aggregate."
    );
}

#[test]
fn an_optional_root_input_is_refused_at_load() {
    let dir = model_project();
    let toml = PEEK_TOML.replace("one_of = \"roots\"", "one_of = \"roots\"\noptional = true");
    write_generator(dir.path(), "peek", &toml, &[("peek.txt.dt", PEEK_TXT)]);
    assert_eq!(
        load_problem(dir.path()),
        "generator.toml: [inputs.root] one_of = \"roots\" cannot be optional: a template reads \
         its model"
    );
}

// ---- a lookup over a model part: `kinds[f.kind]` ----

#[test]
fn kinds_lookup_over_a_model_field() {
    let dir = model_project();
    let template = "{= for f in root.values =}{= f.name =}: {= kinds[f.kind].sqlite =}\n{= end =}";
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", template)]);
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("peek", &[("root", "Workout")]).unwrap();
    assert_eq!(plan.files[0].text, "performed_on: TEXT\nnotes: TEXT\n");

    let template = "{= for m in root.methods =}{= for p in m.params =}{= if p.kind =}{= p.name =}: {= kinds[p.kind].rust =} {= end =}{= end =}{= end =}";
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", template)]);
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("peek", &[("root", "Workout")]).unwrap();
    assert_eq!(
        plan.files[0].text,
        "reps: i64 performed_on: time::Date notes: String "
    );
}

#[test]
fn kinds_lookup_over_a_model_name_is_refused_at_load() {
    let dir = model_project();
    let template = "{= for f in root.values =}\n{= kinds[f.name].rust =}\n{= end =}";
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", template)]);
    assert_eq!(
        load_problem(dir.path()),
        "templates/peek.txt.dt: `{= kinds[f.name].rust =}` (line 2): `f.name` is not a kind; \
         look up the `kind` of a field or a column (`f.kind`, `c.kind`)"
    );

    let template = "{= kinds[root.name].rust =}\n";
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", template)]);
    assert_eq!(
        load_problem(dir.path()),
        "templates/peek.txt.dt: `{= kinds[root.name].rust =}` (line 1): `root.name` is not a \
         kind; look up the `kind` of a field or a column (`f.kind`, `c.kind`)"
    );
}

#[test]
fn kinds_lookup_over_an_empty_kind_stops() {
    let dir = model_project();
    let template = "{= for f in root.owns =}\n{= kinds[f.kind].rust =}\n{= end =}";
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", template)]);
    let rig = PlanRig::new(dir.path());
    let stop = plan_stop(&rig, "peek", &[("root", "Workout")]);
    assert!(
        stop.contains(
            "`kinds[f.kind]` (line 2): `Workout.entries` has no kind: test `f.kind` first"
        ),
        "{stop}"
    );
}

// ---- what use cases need: the constructor, method errors, reference ownership ----

fn workout_model(dir: &Path) -> Value {
    found_in(dir).named("Workout").unwrap().json()
}

fn variants_of(list: &Value) -> Vec<(String, bool)> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|variant| {
            let name = variant["name"].as_str().unwrap().to_string();
            (name, variant["has_data"].as_bool().unwrap())
        })
        .collect()
}

#[test]
fn constructor_is_read_with_its_params() {
    let dir = model_project();
    let constructor = &workout_model(dir.path())["constructor"];
    assert_eq!(constructor["name"], "new");
    assert_eq!(
        names(&constructor["params"]),
        ["owner", "performed_on", "notes"]
    );
    assert_eq!(constructor["params"][0]["role"], "owner");
    assert_eq!(constructor["params"][1]["kind"], "date");
    assert_eq!(
        constructor["params"][1]["address"],
        "Workout.new(performed_on)"
    );
    assert_eq!(constructor["returns"], "Self");
    assert_eq!(constructor["error"], "");
    assert_eq!(variants_of(&constructor["error_variants"]), []);

    let in_a_result = WORKOUT_RS.replace(
        "notes: Option<String>) -> Self {",
        "notes: Option<String>) -> Result<Self, WorkoutError> {",
    );
    let constructor = &read_with(WORKOUT_PATH, &in_a_result, "Workout")["constructor"];
    assert_eq!(constructor["name"], "new");
    assert_eq!(constructor["returns"], "Result<Self, WorkoutError>");
    assert_eq!(constructor["error"], "WorkoutError");
    assert_eq!(
        variants_of(&constructor["error_variants"]),
        [("NoSuchEntry".into(), false), ("BadReps".into(), true)]
    );
}

#[test]
fn missing_constructor_is_a_note_not_a_stop() {
    let dir = model_project();
    let found = found_in(dir.path());
    let exercise = found.named("Exercise").unwrap();
    let model = exercise.json();
    assert_eq!(model["constructor"]["name"], "");
    assert_eq!(names(&model["constructor"]["params"]), Vec::<String>::new());
    assert!(problems(&model).is_empty(), "{:?}", problems(&model));
    assert!(
        read_back_text(exercise).contains(&"  no constructor new: create is left out".to_string())
    );

    let private = WORKOUT_RS.replace("pub fn new(", "fn new(");
    let model = read_with(WORKOUT_PATH, &private, "Workout");
    assert_eq!(
        model["constructor"]["name"], "",
        "a private new is not read"
    );
}

#[test]
fn method_error_variants_are_read_from_the_same_file() {
    let dir = model_project();
    let model = workout_model(dir.path());
    let log_set = &model["methods"][1];
    assert_eq!(log_set["error"], "WorkoutError");
    assert_eq!(
        variants_of(&log_set["error_variants"]),
        [("NoSuchEntry".into(), false), ("BadReps".into(), true)]
    );
    let edit = &model["methods"][2];
    assert_eq!(variants_of(&edit["error_variants"]), []);
}

#[test]
fn error_from_another_file_has_no_variants() {
    let text = EXERCISE_RS.replace(
        "pub fn rename(&mut self, name: String) {",
        "pub fn rename(&mut self, name: String) -> Result<(), crate::errors::NameError> {",
    );
    let model = read_with(
        "src/features/exercises/domain/exercise.rs",
        &text,
        "Exercise",
    );
    let rename = &model["methods"][0];
    assert_eq!(rename["error"], "NameError");
    assert_eq!(variants_of(&rename["error_variants"]), []);
}

#[test]
fn param_reference_has_its_target_and_shared_flag() {
    let dir = model_project();
    let model = workout_model(dir.path());
    let exercise = &model["methods"][0]["params"][0];
    assert_eq!(exercise["role"], "reference");
    assert_eq!(exercise["target"], "Exercise");
    assert_eq!(exercise["target_feature"], "exercises");
    assert_eq!(exercise["target_shared"], true);
    let entry = &model["methods"][1]["params"][0];
    assert_eq!(entry["target"], "");
    assert_eq!(entry["target_feature"], "");
    assert_eq!(entry["target_shared"], false);
}

const PLAN_PATH: &str = "src/features/plans/domain/plan.rs";
const PLAN_RS: &str = r#"use crate::features::accounts::domain::user::UserId;
use crate::features::workouts::domain::workout::WorkoutId;

crate::id_newtype!(PlanId);

pub struct Plan {
    id: PlanId,
    owner: UserId,
    workout: WorkoutId,
}

impl Plan {
    pub(crate) fn from_parts(id: PlanId, owner: UserId, workout: WorkoutId) -> Self {
        Plan { id, owner, workout }
    }
}
"#;

#[test]
fn field_reference_to_an_owned_root_is_not_shared() {
    let model = read_with(PLAN_PATH, PLAN_RS, "Plan");
    let workout = field_of(&model, "Plan", "workout");
    assert_eq!(workout["target"], "Workout");
    assert_eq!(workout["target_shared"], false);
    assert_eq!(model["all_references"][0]["target_shared"], false);

    let dir = model_project();
    let workout = workout_model(dir.path());
    assert_eq!(
        field_of(&workout, "Entry", "exercise")["target_shared"],
        true
    );
    assert_eq!(workout["all_references"][0]["target_shared"], true);
}

#[test]
fn edit_method_is_marked() {
    let dir = model_project();
    let found = found_in(dir.path());
    let model = found.named("Workout").unwrap().json();
    assert_eq!(model["edit"], "edit");
    assert_eq!(model["methods"][2]["edit"], true);
    assert_eq!(model["methods"][0]["edit"], false);
    assert_eq!(found.named("Exercise").unwrap().json()["edit"], "");
}

#[test]
fn kinds_lookup_over_constructor_params() {
    let dir = model_project();
    let template = "{= for p in root.constructor.params =}{= if p.kind =}{= p.name =}:{= kinds[p.kind].rust =} {= end =}{= end =}\n";
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", template)]);
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("peek", &[("root", "Workout")]).unwrap();
    assert_eq!(
        plan.files[0].text,
        "performed_on:time::Date notes:String \n"
    );

    let template = "{= root.constructor =}\n";
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", template)]);
    assert_eq!(
        load_problem(dir.path()),
        "templates/peek.txt.dt: `{= root.constructor =}` (line 1): write \
         `root.constructor.name`: `root.constructor` is the constructor of `root`"
    );
}

#[test]
fn root_pairs_say_shared_constructor_and_edit() {
    let dir = model_project();
    let toml = PEEK_TOML.replace(
        "create   = \"peek/{= root|snake =}.txt\"",
        "create   = \"peek/{= root|snake =}-{= root_shared =}-{= root_has_constructor =}-{= root_has_edit =}.txt\"",
    );
    write_generator(dir.path(), "peek", &toml, &[("peek.txt.dt", PEEK_TXT)]);
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("peek", &[("root", "Workout")]).unwrap();
    assert_eq!(plan.files[0].path, "peek/workout-false-true-true.txt");
    let plan = rig.plan("peek", &[("root", "Exercise")]).unwrap();
    assert_eq!(plan.files[0].path, "peek/exercise-true-false-false.txt");
}

#[test]
fn a_reference_to_a_part_of_the_same_aggregate_is_marked() {
    let text = WORKOUT_RS
        .replace(
            "pub struct Entry {\n    exercise",
            "pub struct Entry {\n    id: EntryId,\n    exercise",
        )
        .replace(
            "    pub fn total_sets",
            "    pub fn remove_entry(&mut self, entry: EntryId) {}\n\n    pub fn total_sets",
        )
        .replace(
            "crate::id_newtype!(WorkoutId);",
            "crate::id_newtype!(WorkoutId);\n\npub struct EntryId(u64);",
        );
    let model = read_with(WORKOUT_PATH, &text, "Workout");
    let remove = &model["methods"][3];
    assert_eq!(remove["params"][0]["target"], "Entry");
    assert_eq!(remove["params"][0]["target_part"], true);
    let exercise = &model["methods"][0]["params"][0];
    assert_eq!(exercise["target_part"], false, "another root");
    assert_eq!(
        model["methods"][1]["params"][0]["target_part"], false,
        "not a reference"
    );
    assert_eq!(field_of(&model, "Entry", "exercise")["target_part"], false);
    assert_eq!(model["all_references"][0]["target_part"], false);
    assert_eq!(model["constructor"]["params"][0]["target_part"], false);

    let plan = read_with(PLAN_PATH, PLAN_RS, "Plan");
    assert_eq!(
        field_of(&plan, "Plan", "workout")["target_part"],
        false,
        "a root in another file"
    );
}

#[test]
fn params_say_optional_and_many_as_fields_do() {
    let text = WORKOUT_RS.replace(
        "    pub fn total_sets",
        "    pub fn plan(&mut self, due_on: Option<time::Date>, tags: Vec<String>) {}\n\n    pub fn total_sets",
    );
    let model = read_with(WORKOUT_PATH, &text, "Workout");
    let plan = &model["methods"][3];
    assert_eq!(plan["name"], "plan");
    let due_on = &plan["params"][0];
    assert_eq!(due_on["optional"], true);
    assert_eq!(due_on["many"], false);
    assert_eq!(due_on["core"], "Date");
    assert_eq!(due_on["kind"], "date");
    let tags = &plan["params"][1];
    assert_eq!(tags["many"], true);
    assert_eq!(tags["optional"], false);
    let notes = &model["constructor"]["params"][2];
    assert_eq!(notes["name"], "notes");
    assert_eq!(notes["optional"], true);
    assert_eq!(model["constructor"]["params"][1]["optional"], false);
}

// ---- review fixes: what a reference names, an optional owner ----

#[test]
fn an_imported_id_names_the_other_root_even_beside_a_local_type_of_that_name() {
    let text = WORKOUT_RS.replace(
        "pub enum WorkoutError {",
        "pub struct Exercise {\n    label: String,\n}\n\npub enum WorkoutError {",
    );
    let model = read_with(WORKOUT_PATH, &text, "Workout");
    for reference in [
        field_of(&model, "Entry", "exercise"),
        &model["methods"][0]["params"][0],
    ] {
        assert_eq!(reference["target"], "Exercise");
        assert_eq!(reference["target_feature"], "exercises");
        assert_eq!(reference["target_part"], false);
        assert_eq!(reference["target_shared"], true);
    }

    let qualified = text
        .replace(
            "use crate::features::exercises::domain::exercise::ExerciseId;\n",
            "",
        )
        .replace(
            "exercise: ExerciseId",
            "exercise: crate::features::exercises::domain::exercise::ExerciseId",
        );
    let model = read_with(WORKOUT_PATH, &qualified, "Workout");
    let exercise = field_of(&model, "Entry", "exercise");
    assert_eq!(
        exercise["target_feature"], "exercises",
        "a path wins over the local type"
    );
    assert_eq!(exercise["target_part"], false);
}

#[test]
fn an_optional_owner_is_one_persons_with_a_note() {
    let text = WORKOUT_RS.replace(
        "    owner: UserId,\n    performed_on",
        "    owner: Option<UserId>,\n    performed_on",
    );
    let dir = model_project();
    write_file(dir.path(), WORKOUT_PATH, &text);
    write_file(dir.path(), "src/features/plans/domain/plan.rs", PLAN_RS);
    let found = found_in(dir.path());
    let workout = found.named("Workout").unwrap();
    let model = workout.json();
    assert_eq!(model["shared"], false);
    assert_eq!(model["owner"], "owner");
    assert!(problems(&model).is_empty(), "{:?}", problems(&model));
    let screen = read_back_text(workout);
    assert!(
        screen.contains(&"  owner     owner → User (owner is optional: rows without one are not shown to anyone)".to_string()),
        "{screen:#?}"
    );
    let plan = found.named("Plan").unwrap().json();
    assert_eq!(field_of(&plan, "Plan", "workout")["target_shared"], false);
}

#[test]
fn a_root_whose_id_is_the_owner_type_reads_the_same_everywhere() {
    let dir = model_project();
    write_file(
        dir.path(),
        "src/features/people/domain/user.rs",
        "pub struct User {\n    id: UserId,\n}\n\nimpl User {\n    pub(crate) fn from_parts() -> Self { todo!() }\n}\n",
    );
    write_file(
        dir.path(),
        "src/features/notes/domain/note.rs",
        "use crate::features::people::domain::user::UserId;\n\npub struct Note {\n    id: NoteId,\n    by: UserId,\n}\n\nimpl Note {\n    pub(crate) fn from_parts() -> Self { todo!() }\n}\n",
    );
    let found = found_in(dir.path());
    let user = found.named("User").unwrap().json();
    assert_eq!(user["shared"], false, "the datum agrees with the index");
}

#[test]
fn the_edit_method_is_listed_once() {
    let text = EXERCISE_RS.replace(
        "    pub fn rename(&mut self, name: String) {\n        self.name = name;\n    }\n}\n",
        "    pub fn rename(&mut self, name: String) {\n        self.name = name;\n    }\n\n    \
         /// Changes the values a person may edit.\n    #[expect(\n        clippy::too_many_arguments,\n        reason = \"edit takes every field\"\n    )]\n    pub fn edit(\n        &mut self,\n        name: String,\n    ) {\n        self.name = name;\n    }\n}\n\n\
         // The other methods go here.\nimpl Exercise {}\n",
    );
    assert!(text.contains("pub fn edit("), "{text}");
    let dir = model_project();
    write_file(
        dir.path(),
        "src/features/exercises/domain/exercise.rs",
        &text,
    );
    let found = found_in(dir.path());
    let exercise = found.named("Exercise").unwrap();
    assert_eq!(names(&exercise.json()["methods"]), ["rename", "edit"]);
    let screen = read_back_text(exercise);
    let edits: Vec<&String> = screen
        .iter()
        .filter(|line| line.contains("edit("))
        .collect();
    assert_eq!(edits.len(), 1, "{screen:#?}");
    assert!(
        edits[0].ends_with("edit(name) · used by update"),
        "the edit method is marked once, by what it is for: {screen:#?}"
    );
}

const KINDS_TYPES: &str = "the kinds' types are bool, time::Date, f64, i64 and String";

#[test]
fn an_unknown_type_lists_the_kinds_types() {
    let model = read_with(
        "src/features/plans/domain/plan.rs",
        "pub struct Plan { id: PlanId, performed_on: NaiveDate }\n\nimpl Plan { pub fn from_parts() -> Self { todo!() } }\n",
        "Plan",
    );
    assert_eq!(
        problems(&model),
        [format!(
            "Plan.performed_on: NaiveDate is not a kind, a type in this file or a reference \
             (…Id); {KINDS_TYPES}"
        )]
    );
}

#[test]
fn a_kind_with_an_empty_type_cell_is_not_listed() {
    // `user` and `ref` have an empty type cell: no `, ,` and no empty entry.
    let model = read_with(
        "src/features/plans/domain/plan.rs",
        "pub struct Plan { id: PlanId, performed_on: NaiveDate }\n\nimpl Plan { pub fn from_parts() -> Self { todo!() } }\n",
        "Plan",
    );
    let why = problems(&model).remove(0);
    assert!(!why.contains(", ,") && !why.contains(", and"), "{why}");
    assert!(why.ends_with(KINDS_TYPES), "{why}");
}

#[test]
fn two_kinds_naming_one_type_list_it_once_and_crate_paths_are_shortened() {
    let dir = model_project();
    let kinds = format!(
        "{KINDS_TOML}\n[kinds.day]\nsuffix = \"\"\nsqlite = \"TEXT\"\nrust = \"time::Date\"\n\
         accepts = \"\"\nsample = \"\"\n\n[kinds.status]\nsuffix = \"\"\nsqlite = \"TEXT\"\n\
         rust = \"crate::features::plans::Status\"\naccepts = \"\"\nsample = \"\"\n"
    );
    write_file(dir.path(), ".sorcerer/spellbook/tables.toml", &kinds);
    write_file(
        dir.path(),
        "src/features/plans/domain/plan.rs",
        "pub struct Plan { id: PlanId, performed_on: NaiveDate }\n\nimpl Plan { pub fn from_parts() -> Self { todo!() } }\n",
    );
    let model = found_in(dir.path()).named("Plan").unwrap().json();
    let why = problems(&model).remove(0);
    assert!(
        why.ends_with("the kinds' types are bool, time::Date, f64, i64, Status and String"),
        "{why}"
    );
}

/// A root whose fields are public but `Plan.name` and `Step.note`.
const PLAN_TWO_PRIVATE: &str = r#"crate::id_newtype!(PlanId);

pub struct Plan {
    pub id: PlanId,
    name: String,
    pub steps: Vec<Step>,
}

pub struct Step {
    pub reps: u32,
    note: String,
}

impl Plan { pub fn from_parts() -> Self { todo!() } }
impl Step { pub fn from_parts() -> Self { todo!() } }
"#;

/// The model.toml of the fixture with `fields = "public"` added.
fn model_toml_with_fields(value: &str) -> String {
    MODEL_TOML.replace(
        "edit        = \"edit\"\n",
        &format!("edit        = \"edit\"\nfields      = \"{value}\"\n"),
    )
}

/// The `Plan` aggregate read in a project whose model.toml has `fields = "public"`.
fn plan_with_fields_public(text: &str) -> Value {
    let dir = model_project();
    write_file(
        dir.path(),
        ".sorcerer/spellbook/model.toml",
        &model_toml_with_fields("public"),
    );
    write_file(dir.path(), PLAN_PATH, text);
    found_in(dir.path())
        .named("Plan")
        .expect("the aggregate is read")
        .json()
}

#[test]
fn fields_public_reports_every_private_field() {
    let model = plan_with_fields_public(PLAN_TWO_PRIVATE);
    assert_eq!(
        problems(&model),
        [
            "Plan.name: Plan.name is private: this project's generated code reads fields directly (write it pub)",
            "Step.note: Step.note is private: this project's generated code reads fields directly (write it pub)",
        ]
    );
}

#[test]
fn fields_public_accepts_pub_fields() {
    let all_public = PLAN_TWO_PRIVATE
        .replace("    name: String", "    pub name: String")
        .replace("    note: String", "    pub note: String");
    let model = plan_with_fields_public(&all_public);
    assert!(problems(&model).is_empty(), "{:?}", problems(&model));
}

#[test]
fn without_the_key_nothing_is_checked() {
    let model = read_with(PLAN_PATH, PLAN_TWO_PRIVATE, "Plan");
    assert!(problems(&model).is_empty(), "{:?}", problems(&model));
}

#[test]
fn fields_other_values_are_refused() {
    let dir = model_project();
    write_file(
        dir.path(),
        ".sorcerer/spellbook/model.toml",
        &model_toml_with_fields("private"),
    );
    assert_eq!(
        project_model_conventions(dir.path()).unwrap_err(),
        "model.toml: fields = \"private\": write fields = \"public\", or leave fields out"
    );
}

// ---- the kinds a root uses, and a loop that keeps one item per value ----

fn used_kinds(model: &Value) -> Vec<String> {
    model["used_kinds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|used| used["kind"].as_str().unwrap().to_string())
        .collect()
}

const TAG_PATH: &str = "src/features/tags/domain/tag.rs";
const TAG_RS: &str = r#"crate::id_newtype!(TagId);

pub struct Tag {
    id: TagId,
    label: String,
    mark: Mark,
}

pub enum Mark {
    Plain,
    Counted { count: u32, on: time::Date },
}

impl Tag {
    pub(crate) fn from_parts(id: TagId, label: String, mark: Mark) -> Self {
        Tag { id, label, mark }
    }
}
"#;

#[test]
fn used_kinds_are_distinct_and_leave_out_empty_kinds() {
    let dir = model_project();
    let workout = found_in(dir.path()).named("Workout").unwrap().json();
    // the id, the owner, the owned types and the reference to Exercise have no kind; text and
    // int are each used twice or more, a float only by the nested Weight
    assert_eq!(used_kinds(&workout), ["date", "float", "int", "text"]);

    let tag = read_with(TAG_PATH, TAG_RS, "Tag");
    // count and on are fields of the variant Counted
    assert_eq!(used_kinds(&tag), ["date", "int", "text"]);
}

#[test]
fn used_kinds_follow_the_import_column() {
    let dir = model_project();
    write_file(
        dir.path(),
        ".sorcerer/spellbook/model.toml",
        &MODEL_TOML.replacen(
            "suffix = \"suffix\" }",
            "suffix = \"suffix\", import = \"import\" }",
            1,
        ),
    );
    let imports = [
        ("[kinds.text]\n", ""),
        ("[kinds.int]\n", ""),
        ("[kinds.float]\n", "use crate::a::UserId;"),
        ("[kinds.bool]\n", ""),
        ("[kinds.date]\n", "use time::Date;"),
        ("[kinds.user]\n", ""),
        ("[kinds.ref]\n", ""),
    ];
    let kinds = imports
        .iter()
        .fold(KINDS_TOML.to_string(), |kinds, (row, import)| {
            kinds.replacen(row, &format!("{row}import  = \"{import}\"\n"), 1)
        });
    write_file(dir.path(), ".sorcerer/spellbook/tables.toml", &kinds);
    let workout = found_in(dir.path()).named("Workout").unwrap().json();
    // kinds with no import first (by key), then by the import text byte by byte: `use crate…`
    // before `use time…`, as a formatter orders the lines
    assert_eq!(used_kinds(&workout), ["int", "text", "float", "date"]);
}

#[test]
fn an_import_column_a_row_lacks_is_refused() {
    let conventions =
        spellbook::domain::model_conventions::read_model_conventions(&MODEL_TOML.replacen(
            "suffix = \"suffix\" }",
            "suffix = \"suffix\", import = \"import\" }",
            1,
        ))
        .unwrap();
    let tables = spellbook::domain::tables::read_tables(KINDS_TOML).unwrap();
    assert_eq!(
        conventions.check_against(&tables).unwrap_err(),
        "kinds: import = \"import\": row `bool` of the kinds table has no `import` (write \
         import = \"\" for a kind that needs none)"
    );
}

#[test]
fn used_kinds_look_up_their_row() {
    let dir = model_project();
    let template = "{= for k in root.used_kinds =}{= kinds[k.kind].sqlite =} {= end =}\n";
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", template)]);
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("peek", &[("root", "Workout")]).unwrap();
    assert_eq!(plan.files[0].text, "TEXT REAL INTEGER TEXT \n");
}

#[test]
fn distinct_must_name_a_value_part() {
    let dir = model_project();
    let template = "{= for t in root.types =}\n{= for f in t.fields distinct kind =}{= f.kind =}{= end =}\n{= end =}\n";
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", template)]);
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("peek", &[("root", "Workout")]).unwrap();
    assert_eq!(plan.files[0].text, "datetext\n\nint\nfloat\n\n");

    let template = "{= for t in root.types distinct fields =}{= end =}\n";
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", template)]);
    assert_eq!(
        load_problem(dir.path()),
        "templates/peek.txt.dt: `{= for t in root.types distinct fields =}` (line 1): \
         `distinct` keeps one item for each value of a text part, and a type of `root` has the \
         text parts depth, form, name, parent, parent_field"
    );
}

// ---- where a method acts: the part whose id it takes, a place in a list, one path down ----

/// A tracker's workout: entries with ids, each with sets with ids and notes, and a method for
/// each way a method can find what it acts on.
const TRACKER_RS: &str = r#"use crate::features::accounts::domain::user::UserId;
use crate::features::exercises::domain::exercise::ExerciseId;

crate::id_newtype!(WorkoutId);

pub struct Workout {
    id: WorkoutId,
    owner: UserId,
    entries: Vec<Entry>,
}

pub struct Entry {
    id: EntryId,
    exercise: ExerciseId,
    sets: Vec<Set>,
    notes: Vec<String>,
}

pub struct Set {
    id: SetId,
    reps: u32,
    weight: Weight,
}

pub struct Weight {
    value: f64,
}

impl Workout {
    pub fn add_entry(&mut self, exercise: ExerciseId) {}
    pub fn log_set(&mut self, entry: EntryId, reps: u32) {}
    pub fn remove_set(&mut self, entry: EntryId, set: SetId) {}
    pub fn drop_set(&mut self, entry: EntryId, set: usize) {}
    pub fn drop_note(&mut self, entry: EntryId, place: usize) {}
    pub fn swap_sets(&mut self, first: SetId, second: SetId) {}
    pub fn move_entry(&mut self, from: usize, to: usize) {}
    pub fn remove_entry(&mut self, position: usize) {}
}
"#;

fn method_named<'v>(model: &'v Value, name: &str) -> &'v Value {
    model["methods"]
        .as_array()
        .unwrap()
        .iter()
        .find(|method| method["name"] == name)
        .unwrap_or_else(|| panic!("no method {name}"))
}

#[test]
fn a_method_acts_on_the_deepest_part_whose_id_it_takes() {
    let model = read_with(WORKOUT_PATH, TRACKER_RS, "Workout");
    let acts_on = |name: &str| method_named(&model, name)["acts_on"].clone();
    assert_eq!(acts_on("add_entry"), "", "no part's id: the root");
    assert_eq!(acts_on("log_set"), "Entry");
    assert_eq!(acts_on("remove_set"), "Set", "the set, inside its entry");
    assert_eq!(acts_on("drop_set"), "Entry");
    let remove_set = &method_named(&model, "remove_set")["params"];
    assert_eq!(remove_set[0]["part"], "Entry");
    assert_eq!(remove_set[1]["part"], "Set");
    let add_entry = &method_named(&model, "add_entry")["params"];
    assert_eq!(add_entry[0]["part"], "", "another root is not a part");
}

#[test]
fn a_position_counts_in_the_list_named_for_it_or_the_only_one() {
    let model = read_with(WORKOUT_PATH, TRACKER_RS, "Workout");
    let counts = |name: &str| method_named(&model, name)["counts"].clone();
    assert_eq!(
        method_named(&model, "drop_set")["params"][1]["role"],
        "position"
    );
    assert_eq!(counts("drop_set"), "sets", "named for its list");
    assert_eq!(counts("log_set"), "", "no position");
    assert_eq!(counts("drop_note"), "", "two lists, no name to choose");
    assert_eq!(counts("move_entry"), "", "two positions");
    assert_eq!(counts("remove_entry"), "entries", "the root's only list");
}

#[test]
fn a_method_is_on_one_path_when_its_ids_and_place_lead_to_one_part() {
    let model = read_with(WORKOUT_PATH, TRACKER_RS, "Workout");
    let one_path = |name: &str| method_named(&model, name)["one_path"].clone();
    for name in [
        "add_entry",
        "log_set",
        "remove_set",
        "drop_set",
        "remove_entry",
    ] {
        assert_eq!(one_path(name), true, "{name}");
    }
    assert_eq!(one_path("drop_note"), false, "its list is not clear");
    assert_eq!(one_path("swap_sets"), false, "two ids of one part");
    assert_eq!(one_path("move_entry"), false, "two places");
}

#[test]
fn a_type_names_the_parts_with_ids_that_hold_it() {
    let model = read_with(WORKOUT_PATH, TRACKER_RS, "Workout");
    assert!(names(&type_of(&model, "Workout")["id_path"]).is_empty());
    assert!(names(&type_of(&model, "Entry")["id_path"]).is_empty());
    assert_eq!(names(&type_of(&model, "Set")["id_path"]), ["Entry"]);
    assert_eq!(
        names(&type_of(&model, "Weight")["id_path"]),
        ["Entry", "Set"]
    );
}

#[test]
fn a_template_places_each_form_by_the_part_it_acts_on() {
    let dir = model_project();
    write_file(dir.path(), WORKOUT_PATH, TRACKER_RS);
    let template = "{= for t in root.types =}\n\
        {= t.name =}({= for a in t.id_path =}{= a.name|snake =} {= end =}):\
        {= for m in root.methods =}{= if m.one_path and m.acts_on == t.name =} {= m.name =}{= end =}{= end =}\n\
        {= end =}";
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", template)]);
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("peek", &[("root", "Workout")]).unwrap();
    assert_eq!(
        plan.files[0].text,
        "Workout():\nEntry(): log_set drop_set\nSet(entry ): remove_set\nWeight(entry set ):\n"
    );
}

/// The tracker with more methods written into `Workout`'s impl.
fn tracker_with(methods: &str) -> String {
    TRACKER_RS.replacen(
        "impl Workout {\n",
        &format!("impl Workout {{\n{methods}"),
        1,
    )
}

#[test]
fn a_position_of_a_part_whose_name_names_none_of_its_lists_is_scattered() {
    let one_list =
        tracker_with("    pub fn move_entry_to(&mut self, entry: EntryId, to: usize) {}\n")
            .replacen("    notes: Vec<String>,\n", "", 1);
    let model = read_with(WORKOUT_PATH, &one_list, "Workout");
    let move_entry_to = method_named(&model, "move_entry_to");
    assert_eq!(move_entry_to["acts_on"], "Entry");
    assert_eq!(move_entry_to["counts"], "", "not the entry's only list");
    assert_eq!(move_entry_to["one_path"], false);
}

#[test]
fn a_position_of_the_root_naming_a_list_elsewhere_is_not_the_roots_only_list() {
    let model = read_with(
        WORKOUT_PATH,
        &tracker_with("    pub fn drop_any_set(&mut self, set: usize) {}\n"),
        "Workout",
    );
    let drop_any_set = method_named(&model, "drop_any_set");
    assert_eq!(drop_any_set["counts"], "", "set names Entry.sets");
    assert_eq!(drop_any_set["one_path"], false);
}

#[test]
fn a_position_counts_in_the_list_of_its_item_type() {
    let rounds = tracker_with("    pub fn drop_round(&mut self, entry: EntryId, set: usize) {}\n")
        .replacen("    sets: Vec<Set>,\n", "    rounds: Vec<Set>,\n", 1);
    let model = read_with(WORKOUT_PATH, &rounds, "Workout");
    assert_eq!(method_named(&model, "drop_round")["counts"], "rounds");
}

#[test]
fn an_optional_position_type_is_not_a_position() {
    let model = read_with(
        WORKOUT_PATH,
        &tracker_with("    pub fn pick(&mut self, entry: EntryId, at: Option<usize>) {}\n"),
        "Workout",
    );
    let at = &method_named(&model, "pick")["params"][1];
    assert_ne!(at["role"], "position", "{at}");
    assert_eq!(method_named(&model, "pick")["counts"], "");
}

#[test]
fn of_two_parts_as_deep_the_method_acts_on_the_last() {
    let two_lists = tracker_with("    pub fn pair(&mut self, entry: EntryId, plan: PlanId) {}\n")
        .replacen(
            "    entries: Vec<Entry>,\n}",
            "    entries: Vec<Entry>,\n    plans: Vec<Plan>,\n}\n\npub struct Plan {\n    id: PlanId,\n}",
            1,
        );
    let model = read_with(WORKOUT_PATH, &two_lists, "Workout");
    assert_eq!(method_named(&model, "pair")["acts_on"], "Plan");
}

#[test]
fn a_part_held_inside_an_enums_variant_is_scattered() {
    let plates = tracker_with(
        "    pub fn remove_plate(&mut self, plate: PlateId) {}\n    pub fn drop_plate(&mut self, plate: usize) {}\n",
    )
    .replacen(
        "    entries: Vec<Entry>,\n}",
        "    entries: Vec<Entry>,\n    load: Load,\n}\n\npub enum Load {\n    Bodyweight,\n    Added { plates: Vec<Plate> },\n}\n\npub struct Plate {\n    id: PlateId,\n    kg: f64,\n}",
        1,
    );
    let model = read_with(WORKOUT_PATH, &plates, "Workout");
    let remove_plate = method_named(&model, "remove_plate");
    assert_eq!(remove_plate["acts_on"], "Plate");
    assert_eq!(
        remove_plate["one_path"], false,
        "no page draws a part of a variant"
    );
    let drop_plate = method_named(&model, "drop_plate");
    assert_eq!(drop_plate["counts"], "", "plate names Load.Added.plates");
    assert_eq!(drop_plate["one_path"], false);
}

/// Reads shapes as the project does, with the language's position type left out, as a
/// language whose `[shape]` names none.
struct ShapesWithoutPosition<'s>(&'s dyn spellbook::ports::shapes::Shapes);

impl spellbook::ports::shapes::Shapes for ShapesWithoutPosition<'_> {
    fn read(
        &self,
        file: &Path,
        text: &str,
    ) -> sorcerer_core::Result<Option<spellbook::domain::file_shape::FileShape>> {
        let shape = self.0.read(file, text)?;
        Ok(shape.map(|mut shape| {
            shape.words.position = String::new();
            shape
        }))
    }
}

#[test]
fn a_language_naming_no_position_type_has_no_positions() {
    let dir = model_project();
    write_file(dir.path(), WORKOUT_PATH, TRACKER_RS);
    let wired = wired_at(dir.path());
    let conventions = project_model_conventions(dir.path()).unwrap().unwrap();
    let tables = project_tables(dir.path()).unwrap();
    let shapes = ShapesWithoutPosition(&wired.shapes);
    let found = find_aggregates(&wired.view, &shapes, &conventions, &tables).unwrap();
    let model = found.named("Workout").unwrap().json();
    let drop_set = method_named(&model, "drop_set");
    assert_ne!(drop_set["params"][1]["role"], "position");
    assert_eq!(drop_set["counts"], "");
    assert_eq!(method_named(&model, "log_set")["acts_on"], "Entry");
    assert_eq!(method_named(&model, "log_set")["one_path"], true);
}

#[test]
fn root_in_file_gives_the_root_line() {
    let dir = model_project();
    let wired = wired_at(dir.path());
    let conventions = project_model_conventions(dir.path()).unwrap().unwrap();
    let text = std::fs::read_to_string(dir.path().join(WORKOUT_PATH)).unwrap();
    let expected = text
        .lines()
        .position(|line| line.starts_with("pub struct Workout "))
        .unwrap() as u32
        + 1;

    let root = root_in_file(
        &wired.view,
        &wired.shapes,
        &conventions,
        Path::new(WORKOUT_PATH),
    )
    .expect("roots matches the file")
    .expect("the file is an aggregate");

    assert_eq!((root.name.as_str(), root.line), ("Workout", expected));
}
