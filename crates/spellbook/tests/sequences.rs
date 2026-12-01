//! Sequences: a pack's steps over a root, loaded strictly, and each step's status worked out from
//! the project (its files, its open holes, its check), never from the record alone.

mod support;

use std::path::Path;

use sorcerer_core::adapters::platform::process::{is_running, shell_words};
use spellbook::adapters::sequence_dir::sequence_trust_reasons;
use spellbook::adapters::wiring::Wired;
use spellbook::domain::aggregate_record::{AggregateRecord, CheckResult};
use spellbook::domain::inputs::root_pairs;
use spellbook::domain::record::OpenHole;
use spellbook::domain::sequence::{HolesRule, Over, Sequence};
use spellbook::domain::step_status::{Checklist, Trusted, steps_text};
use spellbook::ports::holes_store::HolesStore;
use spellbook::ports::sequences::Sequences;
use spellbook::usecases::run_check::{CheckRan, CheckStop, run_check};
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

// Checks.

const WORKOUT_RECORD: &str = ".sorcerer/spellbook/records/workouts.workout.toml";

/// The stash sequence with this check on its second step, both steps' files written.
fn stash_checked_by(command: &[String], timeout_secs: u64) -> tempfile::TempDir {
    let dir = model_project_with_stash();
    let check = toml::Value::Array(command.iter().cloned().map(toml::Value::String).collect());
    write_file(
        dir.path(),
        STASH_PATH,
        &STASH_TOML.replace(
            "holes = \"none\" }",
            &format!("holes = \"none\" }}\ncheck = {check}\ntimeout = {timeout_secs}"),
        ),
    );
    write_file(dir.path(), PEEK_FILE, "workout\n");
    write_file(dir.path(), STOW_FILE, "workouts: id\n");
    dir
}

fn passing() -> Vec<String> {
    shell_words("echo all good", "echo all good")
}

fn failing() -> Vec<String> {
    shell_words("echo one; echo boom; exit 1", "echo one; echo boom; exit 1")
}

/// Runs step `number`'s check of the stash sequence for Workout.
fn check_step(wired: &Wired, number: usize) -> Result<CheckRan, CheckStop> {
    let sources = wired.input_sources();
    let deps = wired.check_deps(&sources);
    let sequence = wired.sequences.named("stash").unwrap().unwrap();
    run_check(&deps, &sequence, "Workout", number)
}

fn record_of(dir: &Path) -> AggregateRecord {
    AggregateRecord::read(&std::fs::read_to_string(dir.join(WORKOUT_RECORD)).unwrap()).unwrap()
}

#[test]
fn check_passes_and_is_kept_against_the_fingerprint() {
    let dir = stash_checked_by(&passing(), 30);
    let wired = wired_at(dir.path());
    let before = checklist_with(&wired, "Workout");
    assert_eq!(
        statuses(&before)[1],
        ("partial", vec!["check not run".to_string()])
    );
    let ran = check_step(&wired, 2).unwrap();
    assert_eq!(ran.result, CheckResult::Passed);
    let record = record_of(dir.path());
    let kept = &record.checks["stow"];
    assert_eq!(kept.result, CheckResult::Passed);
    assert!(kept.covers.starts_with("sha256:"), "{}", kept.covers);
    assert_eq!(
        kept.files,
        vec![
            "src/features/workouts/domain/workout.rs".to_string(),
            STOW_FILE.to_string()
        ]
    );
    let after = checklist_with(&wired, "Workout");
    assert_eq!(statuses(&after)[1], ("done", vec![]));
    let check = after.steps[1].check.as_ref().unwrap();
    assert_eq!(check.state, "passed");
    assert_eq!(check.at.as_deref(), Some(kept.at.as_str()));
}

#[test]
fn edit_to_a_covered_file_makes_the_check_files_changed() {
    let dir = stash_checked_by(&passing(), 30);
    let wired = wired_at(dir.path());
    check_step(&wired, 2).unwrap();
    write_file(dir.path(), STOW_FILE, "workouts: id, name\n");
    let after = checklist_with(&wired, "Workout");
    assert_eq!(
        statuses(&after)[1],
        ("partial", vec!["files changed since the check".to_string()])
    );
    assert_eq!(
        after.steps[1].check.as_ref().unwrap().state,
        "files changed"
    );

    // an edit outside what it covers changes nothing
    write_file(dir.path(), STOW_FILE, "workouts: id\n");
    write_file(dir.path(), "elsewhere.txt", "anything\n");
    assert_eq!(statuses(&checklist_with(&wired, "Workout"))[1].0, "done");
}

#[test]
fn failed_check_is_kept_with_its_time() {
    let dir = stash_checked_by(&failing(), 30);
    let wired = wired_at(dir.path());
    let ran = check_step(&wired, 2).unwrap();
    assert_eq!(ran.result, CheckResult::Failed);
    assert_eq!(ran.output_tail, vec!["one".to_string(), "boom".to_string()]);
    let kept = &record_of(dir.path()).checks["stow"];
    assert_eq!(kept.result, CheckResult::Failed);
    let after = checklist_with(&wired, "Workout");
    assert_eq!(
        statuses(&after)[1],
        ("partial", vec![format!("check failed {}", kept.at)])
    );
    let text = std::fs::read_to_string(dir.path().join(WORKOUT_RECORD)).unwrap();
    assert!(!text.contains("boom"), "the output is never kept: {text}");
}

#[test]
fn check_is_stopped_at_its_timeout_with_its_children() {
    let starts_a_child = shell_words(
        "sleep 30 & echo $! > child.pid; wait",
        "$c = Start-Process ping -ArgumentList '-n','60','127.0.0.1' -PassThru -WindowStyle Hidden; \
         Set-Content -Path child.pid -Value $c.Id; Wait-Process -Id $c.Id",
    );
    let dir = stash_checked_by(&starts_a_child, 2);
    let wired = wired_at(dir.path());
    let started = std::time::Instant::now();
    let ran = check_step(&wired, 2).unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(20));
    assert_eq!(ran.result, CheckResult::Failed);
    assert_eq!(
        ran.output_tail.last().map(String::as_str),
        Some("stopped after 2 s")
    );
    let pid: u32 = std::fs::read_to_string(dir.path().join("child.pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let gone = (0..50).any(|_| {
        if is_running(pid) {
            std::thread::sleep(std::time::Duration::from_millis(100));
            false
        } else {
            true
        }
    });
    assert!(gone, "the child {pid} outlived the timeout");
}

#[test]
fn check_waits_while_holes_are_open() {
    let dir = stash_checked_by(&passing(), 30);
    write_file(dir.path(), STOW_FILE, "workouts: TODO_BODY\n");
    let wired = wired_at(dir.path());
    wired
        .holes
        .replace(vec![
            hole_in(STOW_FILE, 1, "TODO_BODY"),
            hole_in(STOW_FILE, 1, "TODO_BODY"),
        ])
        .unwrap();
    let stop = check_step(&wired, 2).unwrap_err();
    assert_eq!(
        stop,
        CheckStop::Waits(format!("check waits: 2 holes open in {STOW_FILE}"))
    );
    assert!(!dir.path().join(WORKOUT_RECORD).exists());

    std::fs::remove_file(dir.path().join(STOW_FILE)).unwrap();
    let stop = check_step(&wired, 2).unwrap_err();
    assert_eq!(
        stop,
        CheckStop::Waits(format!("check waits: missing {STOW_FILE}"))
    );
}

#[test]
fn check_creates_the_record_when_missing() {
    let dir = stash_checked_by(&passing(), 30);
    let wired = wired_at(dir.path());
    assert!(!dir.path().join(WORKOUT_RECORD).exists());
    check_step(&wired, 2).unwrap();
    let record = record_of(dir.path());
    assert_eq!(record.root, "Workout");
    assert_eq!(record.feature, "workouts");
    assert_eq!(record.shared, Some(false));
    assert!(
        record.shape.lines.contains(&"Set.reps: u32".to_string()),
        "{record:?}"
    );
    assert!(record.steps.is_empty());
    assert_eq!(record.checks.len(), 1);
}

#[test]
fn broken_record_stops_the_check_and_writes_nothing() {
    let dir = stash_checked_by(&passing(), 30);
    let broken = "root = \"Workout\"\nfeature = \"workouts\"\ncolour = \"red\"\n";
    write_file(dir.path(), WORKOUT_RECORD, broken);
    let wired = wired_at(dir.path());
    let stop = check_step(&wired, 2).unwrap_err();
    let CheckStop::Record(said) = stop else {
        panic!("{stop:?}")
    };
    assert!(said.starts_with(WORKOUT_RECORD), "{said}");
    assert!(said.contains("colour"), "{said}");
    assert_eq!(
        std::fs::read_to_string(dir.path().join(WORKOUT_RECORD)).unwrap(),
        broken
    );
}

#[test]
fn sequence_check_needs_trust() {
    let dir = stash_checked_by(&["make".to_string(), "{= root_feature =}".to_string()], 30);
    let reasons = sequence_trust_reasons(dir.path());
    assert_eq!(reasons.len(), 1, "{reasons:?}");
    assert_eq!(
        reasons[0].key,
        ".sorcerer/spellbook/sequences/stash.toml [[steps]] 2 (Stow) check"
    );
    assert_eq!(reasons[0].value, "make {= root_feature =}");

    let plain = model_project_with_stash();
    assert!(sequence_trust_reasons(plain.path()).is_empty());

    let env = sorcerer_core::adapters::env::MapEnv::default().with_user_dirs(dir.path());
    let mut out = Vec::new();
    let code = spellbook::cli::main_with(
        vec!["spellbook".into(), "trust".into()],
        dir.path(),
        &env,
        &|project: sorcerer_core::domain::project::Project| Ok(wired_at(&project.root)),
        &mut out,
        &mut Vec::new(),
    );
    assert_eq!(code, 0);
    let printed = String::from_utf8(out).unwrap();
    assert!(
        printed.contains(".sorcerer/spellbook/sequences/stash.toml [[steps]] 2 (Stow) check = make {= root_feature =}"),
        "{printed}"
    );
}
