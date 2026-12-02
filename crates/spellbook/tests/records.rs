//! The record kept per aggregate: what it holds, how it is written and read back, and when it
//! is too old to seed a proposal.

mod support;

use std::collections::BTreeMap;
use std::path::Path;

use spellbook::adapters::generator_dir::{project_model_conventions, project_tables};
use spellbook::domain::aggregate::Aggregate;
use spellbook::domain::aggregate_record::{
    AggregateRecord, ApprovedTables, CheckResult, CheckRun, RecordAge, ShapeLines, StepRun,
    record_path, record_problem_text,
};
use spellbook::domain::table_changes::TableChanges;
use spellbook::domain::table_layout::{OtherTables, TableLayout};
use spellbook::ports::records::Records;
use spellbook::usecases::find_aggregates::find_aggregates;
use support::*;

const WORKOUT_PATH: &str = "src/features/workouts/domain/workout.rs";

fn stored_project() -> tempfile::TempDir {
    let dir = model_project();
    write_file(
        dir.path(),
        "src/features/exercises/ports/exercise_repo.rs",
        "pub trait ExerciseRepo {}\n",
    );
    dir
}

fn aggregate_in(root: &Path, name: &str) -> Aggregate {
    let wired = wired_at(root);
    let conventions = project_model_conventions(root).unwrap().unwrap();
    let tables = project_tables(root).unwrap();
    let found = find_aggregates(&wired.view, &wired.shapes, &conventions, &tables).unwrap();
    found.named(name).unwrap().clone()
}

/// Workout's record after a persistence step with `weight` given its own table.
fn workout_record(root: &Path) -> AggregateRecord {
    let aggregate = aggregate_in(root, "Workout");
    let conventions = project_model_conventions(root).unwrap().unwrap();
    let tables = project_tables(root).unwrap();
    let changes = TableChanges::read("Workout.entries.sets.weight=table").unwrap();
    let layout = TableLayout::propose(
        &aggregate,
        conventions.tables.as_ref().unwrap(),
        tables.rows("kinds").unwrap(),
        &changes,
        &OtherTables::default(),
    )
    .unwrap();
    AggregateRecord {
        root: "Workout".into(),
        feature: "workouts".into(),
        shape: ShapeLines::of(&aggregate),
        tables: Some(ApprovedTables::of(&layout, &changes)),
        steps: BTreeMap::from([(
            "persistence".to_string(),
            StepRun {
                at: "2026-11-30T19:02:11-05:00".into(),
                files: vec![
                    "migrations/20261130190211_create_workouts.sql".into(),
                    "src/features/workouts/ports/workout_repo.rs".into(),
                ],
            },
        )]),
        shared: Some(false),
        checks: BTreeMap::new(),
        choices: BTreeMap::new(),
    }
}

#[test]
fn record_round_trips_through_text() {
    let dir = stored_project();
    let record = workout_record(dir.path());
    let text = record.written();
    assert!(
        text.starts_with(
            "# Written by spellbook when a step runs for Workout. Commit it.\n\
             # It remembers what the code cannot say. The project, not this file, decides what is done.\n\
             root    = \"Workout\"\n\
             feature = \"workouts\"\n\
             shared  = false\n\n\
             [shape]\n\
             lines = [\n  \"Entry.exercise: ExerciseId\",\n  \"Entry.sets: Vec<Set>\",\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("[tables]\nchanges = [\"Workout.entries.sets.weight=table\"]\n"),
        "{text}"
    );
    assert!(
        text.contains(
            "[[tables.layout]]\nname    = \"workouts\"\naddress = \"Workout\"\ncolumns = [\n  { name = \"id\", address = \"Workout#id\", kind = \"ref\", role = \"id\" },\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("  { name = \"notes\", address = \"Workout.notes\", kind = \"text\", nullable = true, role = \"value\" },\n"),
        "{text}"
    );
    assert!(
        text.ends_with(
            "[steps.persistence]\nat    = \"2026-11-30T19:02:11-05:00\"\nfiles = [\n  \"migrations/20261130190211_create_workouts.sql\",\n  \"src/features/workouts/ports/workout_repo.rs\",\n]\n"
        ),
        "{text}"
    );
    assert_eq!(AggregateRecord::read(&text).unwrap(), record);
    let other = record.other_record(".sorcerer/spellbook/records/workouts.workout.toml");
    assert_eq!(other.tables[0], "workouts");
    assert_eq!(other.tables, ["workouts", "entries", "sets", "weights"]);
}

#[test]
fn record_unknown_key_is_refused_with_file_and_key() {
    let dir = stored_project();
    let text = workout_record(dir.path()).written().replace(
        "feature = \"workouts\"\n",
        "feature = \"workouts\"\ncolour  = \"red\"\n",
    );
    let path = record_path("workouts", "Workout");
    assert_eq!(path, ".sorcerer/spellbook/records/workouts.workout.toml");
    write_file(dir.path(), &path, &text);
    let wired = wired_at(dir.path());
    let problem = wired.records.read("workouts", "Workout").unwrap_err();
    let shown = record_problem_text(&problem);
    assert!(
        shown.starts_with(".sorcerer/spellbook/records/workouts.workout.toml: "),
        "{shown}"
    );
    assert!(shown.contains("`colour`"), "{shown}");

    let nested = workout_record(dir.path())
        .written()
        .replace("role = \"id\" }", "role = \"id\", width = 3 }");
    write_file(dir.path(), &path, &nested);
    let shown = record_problem_text(&wired.records.read("workouts", "Workout").unwrap_err());
    assert!(shown.contains("`width`"), "{shown}");

    assert_eq!(wired.records.read("workouts", "Nope").unwrap(), None);
}

#[test]
fn record_with_unreadable_changes_or_the_wrong_name_is_broken() {
    let dir = stored_project();
    let path = record_path("workouts", "Workout");
    let wired = wired_at(dir.path());

    let text = workout_record(dir.path())
        .written()
        .replace("changes = [", "changes = [\"Workout.entries\", ");
    assert!(text.contains("\"Workout.entries\", "), "{text}");
    write_file(dir.path(), &path, &text);
    let shown = record_problem_text(&wired.records.read("workouts", "Workout").unwrap_err());
    assert_eq!(
        shown,
        ".sorcerer/spellbook/records/workouts.workout.toml: [tables] changes: `Workout.entries`: \
         write address=value, such as Workout.entries=workout_entries or \
         Workout.entries.sets.weight=table"
    );

    let copied = workout_record(dir.path())
        .written()
        .replace("root    = \"Workout\"", "root    = \"Exercise\"");
    write_file(dir.path(), &path, &copied);
    let shown = record_problem_text(&wired.records.read("workouts", "Workout").unwrap_err());
    assert_eq!(
        shown,
        ".sorcerer/spellbook/records/workouts.workout.toml: it says root = \"Exercise\", \
         feature = \"workouts\", whose record is \
         .sorcerer/spellbook/records/workouts.exercise.toml: was it copied? Fix it or delete it"
    );
}

#[test]
fn shape_change_makes_the_record_stale_and_says_what() {
    let dir = stored_project();
    let record = workout_record(dir.path());
    assert_eq!(
        record.age(&aggregate_in(dir.path(), "Workout")),
        RecordAge::Current
    );
    let changed = WORKOUT_RS
        .replacen(
            "    weight: Weight,\n}",
            "    weight: Weight,\n    rpe: u32,\n}",
            1,
        )
        .replacen("    notes: Option<String>,\n", "", 1)
        .replacen("    reps: u32,\n", "    reps: i64,\n", 1);
    write_file(dir.path(), WORKOUT_PATH, &changed);
    assert_eq!(
        record.age(&aggregate_in(dir.path(), "Workout")),
        RecordAge::Stale {
            what_changed: "Set.reps is now i64, Set gained rpe, Workout lost notes".into()
        }
    );
}

#[test]
fn same_shape_in_another_field_order_is_current() {
    let dir = stored_project();
    let record = workout_record(dir.path());
    let reordered = WORKOUT_RS.replacen(
        "    reps: u32,\n    weight: Weight,\n",
        "    weight: Weight,\n    reps: u32,\n",
        1,
    );
    assert_ne!(reordered, WORKOUT_RS);
    write_file(dir.path(), WORKOUT_PATH, &reordered);
    assert_eq!(
        record.age(&aggregate_in(dir.path(), "Workout")),
        RecordAge::Current
    );
}

#[test]
fn records_all_skips_nothing_and_reports_broken_ones() {
    let dir = stored_project();
    let record = workout_record(dir.path());
    write_file(
        dir.path(),
        &record_path("workouts", "Workout"),
        &record.written(),
    );
    write_file(
        dir.path(),
        &record_path("exercises", "Exercise"),
        "root = \"Exercise\"\nfeature = 3\n",
    );
    let wired = wired_at(dir.path());
    let all = wired.records.all();
    let paths: Vec<&str> = all.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(
        paths,
        [
            ".sorcerer/spellbook/records/exercises.exercise.toml",
            ".sorcerer/spellbook/records/workouts.workout.toml"
        ]
    );
    assert!(all[0].1.is_err());
    assert_eq!(all[1].1.as_ref().unwrap(), &record);
}

// ---- remembered choices: `[choices.<input>]` ----

fn record_planned(plan: &spellbook::domain::plan::Plan) -> AggregateRecord {
    let file = plan
        .files
        .iter()
        .find(|file| file.record_of.is_some())
        .expect("the plan writes a record");
    AggregateRecord::read(&file.text).unwrap()
}

#[test]
fn unticked_is_remembered_as_left_out() {
    let dir = model_project_with_verbs();
    let rig = PlanRig::new(dir.path());
    let plan = rig
        .plan("verbs", &[("root", "Workout"), ("methods", "log_set")])
        .unwrap();
    let file = plan.files.iter().find(|f| f.record_of.is_some()).unwrap();
    assert!(
        file.text
            .contains("[choices.methods]\nleft_out = [\"add_entry\"]\n"),
        "{}",
        file.text
    );
    let record = record_planned(&plan);
    assert_eq!(record.choices["methods"].left_out, ["add_entry"]);
    assert!(
        !record.choices.contains_key("writes"),
        "an input not asked is not remembered"
    );
}

#[test]
fn remember_takes_the_default_from_the_record() {
    use spellbook::domain::inputs::Given;
    use spellbook::usecases::choices_for::InputSources;
    use spellbook::usecases::describe_form::describe_form;

    let dir = model_project_with_verbs();
    write_file(dir.path(), EXERCISE_PATH, &exercise_with_new());
    write_file(
        dir.path(),
        EXERCISE_RECORD_PATH,
        "root    = \"Exercise\"\nfeature = \"exercises\"\n\n[shape]\nlines = []\n\n\
         [choices.writes]\nvalue = \"read-only\"\n",
    );
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("verbs", &[("root", "Exercise")]).unwrap();
    assert_eq!(plan.inputs["writes"], "read-only");
    assert!(
        !plan
            .files
            .iter()
            .any(|f| f.path == "verbs/exercises/create.txt"),
        "read-only writes no create"
    );
    assert_eq!(
        record_planned(&plan).choices["writes"].value.as_deref(),
        Some("read-only")
    );

    let sources = InputSources::new(&rig.view, &rig.shapes, &rig.records);
    let given = Given([("root".to_string(), "Exercise".to_string())].into());
    let form = describe_form(&sources, &rig.generator("verbs"), &given, None);
    let writes = form
        .inputs
        .iter()
        .find(|input| input.name == "writes")
        .unwrap();
    assert_eq!(writes.value, "read-only");
    assert_eq!(writes.note.as_deref(), Some("from the record"));

    let given = Given(
        [
            ("root".to_string(), "Exercise".to_string()),
            ("writes".to_string(), "any-signed-in".to_string()),
        ]
        .into(),
    );
    let form = describe_form(&sources, &rig.generator("verbs"), &given, None);
    let writes = form
        .inputs
        .iter()
        .find(|input| input.name == "writes")
        .unwrap();
    assert_eq!(writes.note, None, "a value given is not the record's");
}

#[test]
fn a_record_says_whether_its_aggregate_is_shared() {
    let dir = model_project_with_verbs();
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("verbs", &[("root", "Exercise")]).unwrap();
    let record = record_planned(&plan);
    assert_eq!(record.shared, Some(true));
    let file = plan.files.iter().find(|f| f.record_of.is_some()).unwrap();
    assert!(
        file.text
            .contains("feature = \"exercises\"\nshared  = true\n"),
        "{}",
        file.text
    );
    let plan = rig.plan("verbs", &[("root", "Workout")]).unwrap();
    assert_eq!(record_planned(&plan).shared, Some(false));
}

#[test]
fn record_with_checks_round_trips() {
    let dir = stored_project();
    let record = AggregateRecord {
        shared: Some(false),
        checks: BTreeMap::from([(
            "aggregate".to_string(),
            BTreeMap::from([(
                "persistence".to_string(),
                CheckRun {
                    result: CheckResult::Passed,
                    at: "2026-12-01T01:12:03-05:00".into(),
                    command: vec!["make".into(), "test".into()],
                    covers: "sha256:abc".into(),
                    files: vec!["src/features/workouts/ports/workout_repo.rs".into()],
                    each: BTreeMap::new(),
                },
            )]),
        )]),
        ..workout_record(dir.path())
    };
    let text = record.written();
    assert!(
        text.contains("feature = \"workouts\"\nshared  = false\n"),
        "{text}"
    );
    assert!(
        text.ends_with(
            "[checks.aggregate.persistence]\nresult  = \"passed\"\nat      = \"2026-12-01T01:12:03-05:00\"\n\
             command = [\"make\", \"test\"]\ncovers  = \"sha256:abc\"\nfiles   = [\n  \"src/features/workouts/ports/workout_repo.rs\",\n]\n"
        ),
        "{text}"
    );
    assert_eq!(AggregateRecord::read(&text).unwrap(), record);

    let failed = text.replace("result  = \"passed\"", "result  = \"failed\"");
    assert_eq!(
        AggregateRecord::read(&failed).unwrap().checks["aggregate"]["persistence"].result,
        CheckResult::Failed
    );
    let unknown = text.replace("result  = \"passed\"", "result  = \"green\"");
    assert!(AggregateRecord::read(&unknown).is_err());
}

/// Each covered file's own fingerprint is written on one line after `files`, and read back.
#[test]
fn each_is_written_and_read_back() {
    let dir = stored_project();
    let record = AggregateRecord {
        shared: Some(false),
        checks: BTreeMap::from([(
            "aggregate".to_string(),
            BTreeMap::from([(
                "aggregate".to_string(),
                CheckRun {
                    result: CheckResult::Passed,
                    at: "2026-12-01T01:12:03-05:00".into(),
                    command: vec!["make".into(), "test".into()],
                    covers: "sha256:abc".into(),
                    files: vec!["a/workout.rs".into(), "a/workout_test.rs".into()],
                    each: BTreeMap::from([
                        ("a/workout.rs".to_string(), "sha256:one".to_string()),
                        ("a/workout_test.rs".to_string(), "sha256:two".to_string()),
                    ]),
                },
            )]),
        )]),
        ..workout_record(dir.path())
    };
    let text = record.written();
    assert!(
        text.ends_with(
            "files   = [\n  \"a/workout.rs\",\n  \"a/workout_test.rs\",\n]\n\
             each    = { \"a/workout.rs\" = \"sha256:one\", \"a/workout_test.rs\" = \"sha256:two\" }\n"
        ),
        "{text}"
    );
    assert_eq!(AggregateRecord::read(&text).unwrap(), record);
}

#[test]
fn plan_keeps_checks_and_choices_in_the_record() {
    let dir = model_project_with_stow();
    let kept = "[checks.stash.peek]\nresult = \"failed\"\nat     = \"2026-12-01T01:12:03-05:00\"\n\
                command = [\"make\"]\ncovers = \"sha256:abc\"\nfiles  = [\"peek/workout.txt\"]\n";
    write_file(
        dir.path(),
        ".sorcerer/spellbook/records/workouts.workout.toml",
        &format!("root = \"Workout\"\nfeature = \"workouts\"\n\n[shape]\nlines = []\n\n{kept}"),
    );
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("stow", &[("root", "Workout")]).unwrap();
    let record = plan
        .files
        .iter()
        .find(|file| file.path.ends_with("workouts.workout.toml"))
        .unwrap();
    let read = AggregateRecord::read(&record.text).unwrap();
    assert_eq!(read.shared, Some(false), "{}", record.text);
    assert_eq!(read.checks["stash"]["peek"].covers, "sha256:abc");
    assert_eq!(read.checks["stash"]["peek"].result, CheckResult::Failed);
    assert!(read.steps.contains_key("stow"));
    assert_eq!(read.choices, BTreeMap::new());

    let plan = rig.plan("stow", &[("root", "Exercise")]).unwrap();
    let record = plan
        .files
        .iter()
        .find(|file| file.path.ends_with("exercises.exercise.toml"))
        .unwrap();
    assert!(record.text.contains("shared  = true\n"), "{}", record.text);
}

#[test]
fn a_plan_after_a_check_keeps_the_check_and_the_choices() {
    let dir = model_project_with_verbs();
    let check = "[checks.aggregate.verbs]\nresult  = \"passed\"\nat      = \"2026-12-01T01:12:03-05:00\"\n\
                 command = [\"make\"]\ncovers  = \"sha256:abc\"\nfiles   = []\n";
    write_file(
        dir.path(),
        WORKOUT_RECORD_PATH,
        &workout_record_with(&format!(
            "[choices.methods]\nleft_out = [\"add_entry\"]\n\n{check}"
        )),
    );
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("verbs", &[("root", "Workout")]).unwrap();
    let record = record_planned(&plan);
    assert_eq!(record.checks["aggregate"]["verbs"].covers, "sha256:abc");
    assert_eq!(
        record.checks["aggregate"]["verbs"].result,
        CheckResult::Passed
    );
    assert_eq!(record.choices["methods"].left_out, ["add_entry"]);
    assert!(record.steps.contains_key("verbs"));
}
