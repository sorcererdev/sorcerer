//! Sequences: a pack's steps over a root, loaded strictly, and each step's status worked out from
//! the project (its files, its open holes, its check), never from the record alone.

mod support;

use std::path::Path;

use spellbook::adapters::wiring::Wired;
use spellbook::domain::inputs::root_pairs;
use spellbook::domain::record::OpenHole;
use spellbook::domain::sequence::{HolesRule, Over, Sequence};
use spellbook::domain::step_status::{Checklist, Trusted, steps_text};
use spellbook::ports::holes_store::HolesStore;
use spellbook::ports::sequences::Sequences;
use spellbook::usecases::sequence_status::{StatusDeps, sequence_status};
use support::*;

const PEEK_FILE: &str = "peek/workout.txt";
const STOW_FILE: &str = "stow/workouts/workout.txt";

/// The checklist of `root` in the `stash` sequence, over the project as it is on disk.
fn checklist_of(dir: &Path, root: &str) -> Checklist {
    let wired = wired_at(dir);
    checklist_with(&wired, root)
}

fn checklist_with(wired: &Wired, root: &str) -> Checklist {
    let sources = wired.input_sources();
    let deps = StatusDeps {
        sources: &sources,
        generators: &wired.generators,
        holes: wired.holes_deps(),
    };
    let sequence = wired.sequences.named("stash").unwrap().unwrap();
    sequence_status(&deps, &sequence, root, Trusted::Yes).unwrap()
}

/// The sentence the `stash` sequence is refused with when its file is `text`.
fn refusal_of(text: &str) -> String {
    let dir = model_project_with_stash();
    write_file(dir.path(), STASH_PATH, text);
    let wired = wired_at(dir.path());
    let problem = wired.sequences.named("stash").unwrap().unwrap_err();
    problem.to_string()
}

fn statuses(checklist: &Checklist) -> Vec<(&str, Vec<String>)> {
    checklist
        .steps
        .iter()
        .map(|step| (step.status, step.notes.clone()))
        .collect()
}

fn hole_in(file: &str, line: u32, placeholder: &str) -> OpenHole {
    OpenHole {
        generation: "g1".into(),
        generator: "stow".into(),
        file: file.into(),
        line,
        name: "body".into(),
        kind: "text".into(),
        instruction: "fill it".into(),
        guide: None,
        placeholder: placeholder.into(),
        edges: String::new(),
        frame: Vec::new(),
    }
}

#[test]
fn sequence_loads_and_lists_its_steps() {
    let dir = model_project_with_stash();
    let wired = wired_at(dir.path());
    let all: Vec<Sequence> = wired
        .sequences
        .all()
        .into_iter()
        .map(Result::unwrap)
        .collect();
    assert_eq!(all.len(), 1);
    let stash = &all[0];
    assert_eq!(stash.id, "stash");
    assert_eq!(stash.name, "Stash");
    assert_eq!(stash.over, Over::Roots);
    assert_eq!(stash.input, "root");
    let steps: Vec<(&str, &str, HolesRule)> = stash
        .steps
        .iter()
        .map(|step| (step.name.as_str(), step.generator.as_str(), step.done.holes))
        .collect();
    assert_eq!(
        steps,
        vec![
            ("Peek", "peek", HolesRule::Allowed),
            ("Stow", "stow", HolesRule::NoneOpen)
        ]
    );
    assert!(stash.steps.iter().all(|step| step.check.is_none()));
}

#[test]
fn sequence_unknown_key_is_refused_with_file_and_key() {
    let said = refusal_of(
        &STASH_TOML.replace("over    = \"roots\"", "over = \"roots\"\ncolour = \"red\""),
    );
    assert!(
        said.starts_with(".sorcerer/spellbook/sequences/stash.toml: "),
        "{said}"
    );
    assert!(said.contains("colour"), "{said}");

    let said = refusal_of(&STASH_TOML.replace("over    = \"roots\"", "over = \"tables\""));
    assert!(
        said.contains("over = \"tables\": only \"roots\" is known"),
        "{said}"
    );
}

#[test]
fn sequence_step_generator_without_the_input_is_refused() {
    let said = refusal_of(&STASH_TOML.replace("input   = \"root\"", "input = \"model\""));
    assert!(
        said.contains("[[steps]] 1 (Peek): generator `peek` has no input `model`"),
        "{said}"
    );
    let said = refusal_of(&STASH_TOML.replace("generator = \"stow\"", "generator = \"stew\""));
    assert!(
        said.contains("[[steps]] 2 (Stow): the project has no generator `stew`"),
        "{said}"
    );
}

#[test]
fn sequence_same_generator_twice_is_refused() {
    let said = refusal_of(&STASH_TOML.replace("generator = \"stow\"", "generator = \"peek\""));
    assert!(
        said.contains("[[steps]] 2 (Stow): generator `peek` is already step 1"),
        "{said}"
    );
}

#[test]
fn sequence_template_with_an_unknown_pair_is_refused() {
    let said = refusal_of(&STASH_TOML.replace("peek/{= root|snake =}.txt", "{= dir =}/peek.txt"));
    assert!(
        said.contains("[[steps]] 1 (Peek): done.exists: `dir`"),
        "{said}"
    );
    assert!(
        said.contains("root, root_feature, root_file, root_shared"),
        "{said}"
    );

    let said =
        refusal_of(&STASH_TOML.replace("{= root|snake =}.txt\"] }", "{= root|snak =}.txt\"] }"));
    assert!(said.contains("snak"), "{said}");

    let said = refusal_of(&STASH_TOML.replace(
        "holes = \"none\" }",
        "holes = \"none\", picks = \"methods\" }",
    ));
    assert!(
        said.contains("done.picks needs a picks input (spellbook 4b)"),
        "{said}"
    );
}

#[test]
fn check_must_be_an_array_with_a_timeout() {
    let step_one = "done      = { exists = [\"peek/{= root|snake =}.txt\"] }";
    let said = refusal_of(&STASH_TOML.replace(
        step_one,
        &format!("{step_one}\ncheck = \"make test\"\ntimeout = 5"),
    ));
    assert!(
        said.contains("[[steps]] 1 (Peek): check is the command as an array"),
        "{said}"
    );

    let said = refusal_of(&STASH_TOML.replace(
        step_one,
        &format!("{step_one}\ncheck = [\"make\", \"test\"]"),
    ));
    assert!(said.contains("a check needs timeout, in seconds"), "{said}");

    let dir = model_project_with_stash();
    write_file(
        dir.path(),
        STASH_PATH,
        &STASH_TOML.replace(
            step_one,
            &format!("{step_one}\ncheck = [\"make\", \"{{= root_feature =}}\"]\ntimeout = 5"),
        ),
    );
    let wired = wired_at(dir.path());
    let stash = wired.sequences.named("stash").unwrap().unwrap();
    let check = stash.steps[0].check.as_ref().unwrap();
    assert_eq!(check.timeout_secs, 5);
    assert_eq!(check.args, vec!["make", "{= root_feature =}"]);
}

#[test]
fn status_not_started_when_no_output() {
    let dir = model_project_with_stash();
    let checklist = checklist_of(dir.path(), "Workout");
    assert_eq!(
        statuses(&checklist),
        vec![
            ("not started", vec![]),
            ("waits", vec!["waits for step 1".to_string()])
        ]
    );
    assert_eq!(checklist.root, "Workout");
    let roots: Vec<&str> = checklist.roots.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(roots, vec!["exercises · Exercise", "workouts · Workout"]);
}

#[test]
fn status_partial_names_missing_files() {
    let dir = model_project_with_stash();
    write_file(
        dir.path(),
        STASH_PATH,
        &STASH_TOML.replace(
            "exists = [\"peek/{= root|snake =}.txt\"]",
            "exists = [\"peek/{= root|snake =}.txt\", \"peek/{= root_feature =}.md\"]",
        ),
    );
    write_file(dir.path(), PEEK_FILE, "workout\n");
    let checklist = checklist_of(dir.path(), "Workout");
    assert_eq!(
        statuses(&checklist)[0],
        ("partial", vec!["missing peek/workouts.md".to_string()])
    );
    assert_eq!(checklist.steps[0].line, "workout.txt");
    assert_eq!(checklist.steps[1].status, "waits");
}

#[test]
fn status_partial_names_open_holes_in_covered_files_only() {
    let dir = model_project_with_stash();
    write_file(dir.path(), PEEK_FILE, "workout\n");
    write_file(dir.path(), STOW_FILE, "workouts: TODO_BODY\n");
    write_file(dir.path(), "elsewhere.txt", "TODO_BODY\n");
    let wired = wired_at(dir.path());
    wired
        .holes
        .replace(vec![
            hole_in("elsewhere.txt", 1, "TODO_BODY"),
            hole_in(STOW_FILE, 1, "TODO_BODY"),
        ])
        .unwrap();
    let checklist = checklist_with(&wired, "Workout");
    assert_eq!(
        statuses(&checklist),
        vec![
            ("done", vec![]),
            (
                "partial",
                vec!["1 hole open in stow/workouts/workout.txt".to_string()]
            )
        ]
    );

    write_file(dir.path(), STOW_FILE, "workouts: id\n");
    let checklist = checklist_of(dir.path(), "Workout");
    assert_eq!(checklist.steps[1].status, "done");
}

#[test]
fn later_step_waits_and_names_the_earlier() {
    let dir = model_project_with_stash();
    write_file(dir.path(), STOW_FILE, "workouts: id\n");
    let checklist = checklist_of(dir.path(), "Workout");
    assert_eq!(
        statuses(&checklist),
        vec![
            ("not started", vec![]),
            ("waits", vec!["waits for step 1".to_string()])
        ]
    );
    let drawn = steps_text(&checklist);
    assert_eq!(
        drawn,
        vec![
            "Stash   workouts · Workout",
            "",
            "  ○ 1  Peek  not started",
            "  ○ 2  Stow  waits for step 1",
        ]
    );
}

#[test]
fn status_ignores_the_record() {
    let dir = model_project_with_stash();
    write_file(dir.path(), PEEK_FILE, "workout\n");
    write_file(dir.path(), STOW_FILE, "workouts: id\n");
    write_file(
        dir.path(),
        ".sorcerer/spellbook/records/workouts.workout.toml",
        "root = \"Workout\"\nfeature = \"workouts\"\n\n[shape]\nlines = []\n\n\
         [steps.stow]\nat = \"2026-11-30T19:02:11-05:00\"\nfiles = [\"stow/workouts/workout.txt\"]\n",
    );
    let with_record = checklist_of(dir.path(), "Workout");
    std::fs::remove_file(
        dir.path()
            .join(".sorcerer/spellbook/records/workouts.workout.toml"),
    )
    .unwrap();
    let without = checklist_of(dir.path(), "Workout");
    assert_eq!(with_record, without);
    assert_eq!(statuses(&without), vec![("done", vec![]), ("done", vec![])]);
}

#[test]
fn root_pairs_include_file_and_shared() {
    let dir = model_project();
    let wired = wired_at(dir.path());
    let conventions = spellbook::adapters::generator_dir::project_model_conventions(dir.path())
        .unwrap()
        .unwrap();
    let tables = spellbook::adapters::generator_dir::project_tables(dir.path()).unwrap();
    let found = spellbook::usecases::find_aggregates::find_aggregates(
        &wired.view,
        &wired.shapes,
        &conventions,
        &tables,
    )
    .unwrap();
    let pairs = |name: &str| root_pairs("root", &found.named(name).unwrap().datum());
    assert_eq!(
        pairs("Workout"),
        vec![
            ("root".to_string(), "Workout".to_string()),
            ("root_feature".into(), "workouts".into()),
            (
                "root_file".into(),
                "src/features/workouts/domain/workout.rs".into()
            ),
            ("root_shared".into(), "false".into()),
        ]
    );
    assert_eq!(pairs("Exercise")[3], ("root_shared".into(), "true".into()));

    // a generator's one-line template reads them too
    write_generator(
        dir.path(),
        "peek",
        &PEEK_TOML.replace(
            "peek/{= root|snake =}.txt",
            "peek/{= root_shared =}/{= root_file =}.txt",
        ),
        &[("peek.txt.dt", PEEK_TXT)],
    );
    let rig = PlanRig::new(dir.path());
    let plan = rig.plan("peek", &[("root", "Exercise")]).unwrap();
    let created: Vec<String> = plan.files.iter().map(|file| file.path.clone()).collect();
    assert!(
        created.contains(&"peek/true/src/features/exercises/domain/exercise.rs.txt".to_string()),
        "{created:?}"
    );
}
