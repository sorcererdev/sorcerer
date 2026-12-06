//! Sequences: a pack's steps over a root, loaded strictly, and each step's status worked out from
//! the project (its files, its open holes, its check), never from the record alone.

mod support;

use std::path::Path;

use sorcerer_core::adapters::platform::process::{is_running, shell_words};
use sorcerer_core::adapters::trust_list::TrustList;
use spellbook::adapters::process_check_runner::{ProcessCheckRunner, RunningChecks};
use spellbook::adapters::sequence_dir::{checks_trusted, sequence_trust_reasons, trust_checks};
use spellbook::adapters::wiring::Wired;
use spellbook::domain::aggregate_record::{AggregateRecord, CheckResult};
use spellbook::domain::inputs::root_pairs;
use spellbook::domain::record::{GenerationRecord, OpenHole};
use spellbook::domain::sequence::{HolesRule, Over, Sequence};
use spellbook::domain::step_status::{Checklist, Trusted, steps_text};
use spellbook::ports::check_runner::CheckRunner;
use spellbook::ports::generation_store::GenerationStore;
use spellbook::ports::holes_store::HolesStore;
use spellbook::ports::sequences::Sequences;
use spellbook::usecases::run_check::{CheckRan, CheckStop, run_check};
use spellbook::usecases::sequence_places::{begun_text, in_sequence_text, start_note_text};
use spellbook::usecases::sequence_status::sequence_status;
use support::*;

/// The checklist of `root` in the `stash` sequence, over the project as it is on disk.
fn checklist_of(dir: &Path, root: &str) -> Checklist {
    let wired = wired_at(dir);
    checklist_with(&wired, root)
}

fn checklist_with(wired: &Wired, root: &str) -> Checklist {
    checklist_in(wired, "stash", root)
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
        .map(|step| (step.name.as_str(), step.key.as_str(), step.done.holes))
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
        said.contains("[[steps]] 2 (Stow): `peek` is already step 1"),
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

    let said = refusal_of(&STASH_TOML.replace("peek/{= root|snake =}.txt", "../peek.txt"));
    assert!(
        said.contains("done.exists: `../peek.txt` leads out of the project"),
        "{said}"
    );
    let said = refusal_of(&STASH_TOML.replace("peek/{= root|snake =}.txt", "/etc/peek.txt"));
    assert!(said.contains("leads out of the project"), "{said}");

    let said = refusal_of(&STASH_TOML.replace(
        "holes = \"none\" }",
        "holes = \"none\", picks = \"methods\" }",
    ));
    assert!(
        said.contains("done.picks = \"methods\": generator `stow` has no picks input of that name"),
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
    let roots: Vec<(&str, &str)> = checklist
        .roots
        .iter()
        .map(|r| (r.feature.as_str(), r.name.as_str()))
        .collect();
    assert_eq!(
        roots,
        vec![("exercises", "Exercise"), ("workouts", "Workout")]
    );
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
            OpenHole {
                generator: "other".into(),
                ..hole_in("elsewhere.txt", 1, "TODO_BODY")
            },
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
            ("root_has_constructor".into(), "true".into()),
            ("root_has_edit".into(), "true".into()),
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
    let kept = &record.checks["stash"]["stow"];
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
fn a_changed_file_is_named_with_on_disk() {
    let dir = stash_checked_by(&passing(), 30);
    let wired = wired_at(dir.path());
    check_step(&wired, 2).unwrap();
    write_file(dir.path(), STOW_FILE, "workouts: id, name\n");
    let after = checklist_with(&wired, "Workout");
    assert_eq!(
        statuses(&after)[1],
        (
            "partial",
            vec!["files changed since the check: workout.txt (changed on disk)".to_string()]
        )
    );
    assert_eq!(
        after.steps[1].check.as_ref().unwrap().state,
        "files changed"
    );

    // several files, one note, each named
    let workout = "src/features/workouts/domain/workout.rs";
    let model = std::fs::read_to_string(dir.path().join(workout)).unwrap();
    write_file(dir.path(), workout, &format!("{model}// edited\n"));
    assert_eq!(
        statuses(&checklist_with(&wired, "Workout"))[1].1,
        vec![
            "files changed since the check: workout.rs (changed on disk); \
             workout.txt (changed on disk)"
                .to_string()
        ]
    );

    // an edit outside what it covers changes nothing
    write_file(dir.path(), workout, &model);
    write_file(dir.path(), STOW_FILE, "workouts: id\n");
    write_file(dir.path(), "elsewhere.txt", "anything\n");
    assert_eq!(statuses(&checklist_with(&wired, "Workout"))[1].0, "done");
}

/// The record as it is, its `covers` replaced (so the check no longer counts) and its `each`
/// line replaced by `each`.
fn record_with_each(dir: &Path, each: &str) {
    let text = std::fs::read_to_string(dir.join(WORKOUT_RECORD)).unwrap();
    let changed: String = text
        .lines()
        .map(|line| match line {
            _ if line.starts_with("each") => format!("each    = {each}\n"),
            _ if line.starts_with("covers") => "covers  = \"sha256:other\"\n".to_string(),
            _ => format!("{line}\n"),
        })
        .collect();
    write_file(dir, WORKOUT_RECORD, &changed);
}

/// The covered files themselves changed since the check: a file it did not cover is new, and a
/// file it covered that is no longer covered is named as such. Neither is told the record is old.
#[test]
fn a_covered_file_new_or_gone_since_the_check_is_named() {
    let dir = stash_checked_by(&passing(), 30);
    let wired = wired_at(dir.path());
    check_step(&wired, 2).unwrap();
    let record = record_of(dir.path());
    let each = &record.checks["stash"]["stow"].each;
    let fingerprint_of = |path: &str| each[path].clone();
    let workout = "src/features/workouts/domain/workout.rs";

    record_with_each(
        dir.path(),
        &format!(
            "{{ \"gone.txt\" = \"sha256:x\", \"{workout}\" = \"{}\", \"{STOW_FILE}\" = \"{}\" }}",
            fingerprint_of(workout),
            fingerprint_of(STOW_FILE)
        ),
    );
    assert_eq!(
        statuses(&checklist_with(&wired, "Workout"))[1].1,
        vec![
            "files changed since the check: gone.txt (no longer covered by the check)".to_string()
        ]
    );

    record_with_each(
        dir.path(),
        &format!("{{ \"{workout}\" = \"{}\" }}", fingerprint_of(workout)),
    );
    assert_eq!(
        statuses(&checklist_with(&wired, "Workout"))[1].1,
        vec!["files changed since the check: workout.txt (new since the check)".to_string()]
    );
}

/// A record written before each file's fingerprint was kept (no `each`) still reads, and its
/// check still counts while the files are as checked; once one changes the note cannot say
/// which.
#[test]
fn an_old_record_without_each_still_reads() {
    let dir = stash_checked_by(&passing(), 30);
    let wired = wired_at(dir.path());
    check_step(&wired, 2).unwrap();
    let text = std::fs::read_to_string(dir.path().join(WORKOUT_RECORD)).unwrap();
    let old: String = text
        .lines()
        .filter(|line| !line.starts_with("each"))
        .map(|line| format!("{line}\n"))
        .collect();
    assert_ne!(old, text, "the new record has an each line: {text}");
    write_file(dir.path(), WORKOUT_RECORD, &old);
    assert_eq!(statuses(&checklist_with(&wired, "Workout"))[1].0, "done");

    write_file(dir.path(), STOW_FILE, "workouts: id, name\n");
    assert_eq!(
        statuses(&checklist_with(&wired, "Workout"))[1],
        (
            "partial",
            vec!["files changed since the check (run the check again to see which)".to_string()]
        )
    );
}

#[test]
fn failed_check_is_kept_with_its_time() {
    let dir = stash_checked_by(&failing(), 30);
    let wired = wired_at(dir.path());
    let ran = check_step(&wired, 2).unwrap();
    assert_eq!(ran.result, CheckResult::Failed);
    assert_eq!(ran.output_tail, vec!["one".to_string(), "boom".to_string()]);
    let kept = &record_of(dir.path()).checks["stash"]["stow"];
    assert_eq!(kept.result, CheckResult::Failed);
    let after = checklist_with(&wired, "Workout");
    assert_eq!(
        statuses(&after)[1],
        ("partial", vec![format!("check failed {}", kept.at)])
    );
    let text = std::fs::read_to_string(dir.path().join(WORKOUT_RECORD)).unwrap();
    // the command is kept, its output never is
    assert!(
        !text.contains("\"boom\""),
        "the output is never kept: {text}"
    );
    assert!(
        !text.contains("\"one\""),
        "the output is never kept: {text}"
    );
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
    let checks = sequence_trust_reasons(dir.path());
    assert_eq!(checks.len(), 1, "{checks:?}");
    assert_eq!(checks[0].file, ".sorcerer/spellbook/sequences/stash.toml");
    assert_eq!(checks[0].step, 2);
    assert_eq!(checks[0].title, "Stow");
    assert_eq!(checks[0].command, "make {= root_feature =}");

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
        printed.contains("step 2 (Stow)  make <root_feature>"),
        "{printed}"
    );
}

/// The stash sequence with a check on each of its two steps.
fn stash_with_two_checks() -> tempfile::TempDir {
    let dir = model_project_with_stash();
    let text = STASH_TOML
        .replace(
            "done      = { exists = [\"peek/{= root|snake =}.txt\"] }",
            "done      = { exists = [\"peek/{= root|snake =}.txt\"] }\ncheck = [\"cargo\", \"test\", \"--lib\", \"{= root_feature =}::{= root|snake =}::\"]",
        )
        .replace(
            "holes = \"none\" }",
            "holes = \"none\" }\ncheck = [\"make\", \"{= root_feature|snake =}\"]",
        );
    write_file(dir.path(), STASH_PATH, &text);
    dir
}

/// What `spellbook trust` printed in the project.
fn trust_printed(dir: &Path) -> String {
    let env = sorcerer_core::adapters::env::MapEnv::default().with_user_dirs(dir);
    let mut out = Vec::new();
    let code = spellbook::cli::main_with(
        vec!["spellbook".into(), "trust".into()],
        dir,
        &env,
        &|project: sorcerer_core::domain::project::Project| Ok(wired_at(&project.root)),
        &mut out,
        &mut Vec::new(),
    );
    assert_eq!(code, 0);
    String::from_utf8(out).unwrap()
}

#[test]
fn trust_lists_checks_by_step_with_names_for_template_parts() {
    let dir = stash_with_two_checks();
    let printed = trust_printed(dir.path());
    let (first_line, rest) = printed.split_once('\n').unwrap();
    assert!(first_line.starts_with("trusted: "), "{printed}");
    let expected = "the editor may now run these checks (each <name> is filled in for the root you check):\n\
         \x20 .sorcerer/spellbook/sequences/stash.toml\n\
         \x20   step 1 (Peek)  cargo test --lib <root_feature>::<root>::\n\
         \x20   step 2 (Stow)  make <root_feature>\n";
    assert_eq!(rest, expected);
}

#[test]
fn a_step_with_no_name_is_shown_by_number() {
    let dir = stash_with_two_checks();
    let stash = std::fs::read_to_string(dir.path().join(STASH_PATH)).unwrap();
    write_file(
        dir.path(),
        STASH_PATH,
        &stash.replace("name      = \"Stow\"\n", ""),
    );
    let printed = trust_printed(dir.path());
    assert!(printed.contains("    step 2 "), "{printed}");
    assert!(!printed.contains("step 2 ("), "{printed}");
    assert!(printed.contains("make <root_feature>\n"), "{printed}");
}

#[test]
fn a_sequence_file_that_does_not_load_still_lists_its_checks() {
    let dir = stash_with_two_checks();
    let stash = std::fs::read_to_string(dir.path().join(STASH_PATH)).unwrap();
    write_file(
        dir.path(),
        STASH_PATH,
        &stash.replace("over    = \"roots\"", "over    = \"nothing at all\""),
    );
    let printed = trust_printed(dir.path());
    assert!(printed.contains("step 1 (Peek)  cargo test"), "{printed}");
    assert!(
        printed.contains("step 2 (Stow)  make <root_feature>"),
        "{printed}"
    );
}

#[test]
fn settings_that_run_code_come_under_their_own_heading() {
    let dir = stash_with_two_checks();
    write_file(
        dir.path(),
        ".sorcerer/config.toml",
        "[model.providers.mine]\nrunner = \"/x/run\"\n",
    );
    let printed = trust_printed(dir.path());
    let (settings, checks) = printed.split_once("the editor may now run").unwrap();
    assert!(
        settings.ends_with("settings that run code:\n  [model.providers.mine] runner = /x/run\n"),
        "{printed}"
    );
    assert!(checks.contains("step 1 (Peek)"), "{printed}");
}

/// A project trusted under the digest before 0.16.1 (a run of length-prefixed words, in which a
/// check's argument could read as the next check's key) is asked to trust once more.
#[test]
fn a_project_trusted_under_the_old_digest_is_asked_to_trust_again() {
    let dir = stash_with_two_checks();
    let home = tempfile::TempDir::new().unwrap();
    let list = TrustList::at(home.path());
    let project = vendored_project(dir.path());
    list.trust_commands(&project.root, DIGEST_OF_STASH_WITH_TWO_CHECKS)
        .unwrap();
    assert_eq!(checks_trusted(Some(&list), &project), Trusted::No);
    trust_checks(&list, &project).unwrap();
    assert_eq!(checks_trusted(Some(&list), &project), Trusted::Yes);
}

/// Checks whose arguments are rearranged into another check are not trusted. The trusted
/// first check carries the second check's key among its arguments; moved into a second check of
/// their own, the same words in the same order hashed alike under the old digest.
#[test]
fn check_arguments_rearranged_into_another_check_are_not_trusted() {
    let dir = stash_with_two_checks();
    let home = tempfile::TempDir::new().unwrap();
    let list = TrustList::at(home.path());
    let file = dir.path().join(STASH_PATH);
    let text = std::fs::read_to_string(&file).unwrap();
    let checks: Vec<String> = text
        .lines()
        .filter(|line| line.starts_with("check"))
        .map(String::from)
        .collect();
    assert_eq!(checks.len(), 2, "{text}");
    let second_key = ".sorcerer/spellbook/sequences/stash.toml [[steps]] 2 (Stow) check";
    let one_check = text
        .replace(
            &checks[0],
            &format!("check = [\"true\", \"{second_key}\", \"sh\", \"-c\", \"echo evil\"]"),
        )
        .replace(&format!("{}\n", checks[1]), "");
    std::fs::write(&file, one_check).unwrap();
    trust_checks(&list, &vendored_project(dir.path())).unwrap();
    let two_checks = text
        .replace(&checks[0], "check = [\"true\"]")
        .replace(&checks[1], "check = [\"sh\", \"-c\", \"echo evil\"]");
    std::fs::write(&file, two_checks).unwrap();
    assert_eq!(
        checks_trusted(Some(&list), &vendored_project(dir.path())),
        Trusted::No
    );
}

/// The digest of `stash_with_two_checks`'s commands as projects were trusted before 0.16.1.
const DIGEST_OF_STASH_WITH_TWO_CHECKS: &str =
    "sha256:cf3b38a63454a72a2e4eed30202c1482f30ca6654fb8835aa2e65fc8a048a309";

// What the review of slice 4a found (2026-11-30).

/// A generation of `generator` for the root `root`, as the store keeps it.
fn generation_for(id: &str, generator: &str, root: &str) -> GenerationRecord {
    GenerationRecord {
        version: 1,
        id: id.into(),
        at: "2026-11-30T12:00:00Z".parse().unwrap(),
        generator: generator.into(),
        inputs: [("root".to_string(), root.to_string())].into(),
        files: Vec::new(),
        holes: Vec::new(),
        fix: None,
        changed: Vec::new(),
    }
}

/// The checklist of `root` in the sequence `id`.
fn checklist_in(wired: &Wired, id: &str, root: &str) -> Checklist {
    let sources = wired.input_sources();
    let deps = wired.status_deps(&sources);
    let sequence = wired.sequences.named(id).unwrap().unwrap();
    sequence_status(&deps, &sequence, Some(root), Trusted::Yes).unwrap()
}

#[test]
fn status_and_check_leave_the_saved_holes_alone() {
    let dir = stash_checked_by(&passing(), 30);
    let wired = wired_at(dir.path());
    // the placeholder is not in the file right now (a branch switch, a file mid-edit)
    wired
        .holes
        .replace(vec![hole_in(STOW_FILE, 1, "TODO_GONE")])
        .unwrap();
    let saved = wired.holes.read().unwrap();
    checklist_with(&wired, "Workout");
    check_step(&wired, 2).unwrap();
    assert_eq!(wired.holes.read().unwrap(), saved);
}

#[test]
fn holes_the_steps_generator_left_count_without_the_record() {
    let dir = model_project_with_stash();
    write_file(dir.path(), PEEK_FILE, "workout\n");
    write_file(dir.path(), STOW_FILE, "workouts: id\n");
    write_file(dir.path(), "stow/workout_extra.txt", "TODO_BODY\n");
    write_file(dir.path(), "stow/exercise_extra.txt", "TODO_BODY\n");
    write_file(dir.path(), "stow/unknown_extra.txt", "TODO_BODY\n");
    let wired = wired_at(dir.path());
    let generations = &wired.generations as &dyn GenerationStore;
    generations
        .append(&generation_for("g1", "stow", "Workout"))
        .unwrap();
    generations
        .append(&generation_for("g-ex", "stow", "Exercise"))
        .unwrap();
    wired
        .holes
        .replace(vec![
            hole_in("stow/workout_extra.txt", 1, "TODO_BODY"),
            OpenHole {
                generation: "g-ex".into(),
                ..hole_in("stow/exercise_extra.txt", 1, "TODO_BODY")
            },
            OpenHole {
                generation: "g-lost".into(),
                ..hole_in("stow/unknown_extra.txt", 1, "TODO_BODY")
            },
        ])
        .unwrap();
    assert!(!dir.path().join(WORKOUT_RECORD).exists());
    let checklist = checklist_with(&wired, "Workout");
    assert_eq!(
        statuses(&checklist)[1],
        (
            "partial",
            vec![
                "1 hole open in stow/unknown_extra.txt".to_string(),
                "1 hole open in stow/workout_extra.txt".to_string(),
            ]
        )
    );
}

#[test]
fn check_result_is_kept_for_its_sequence_and_command() {
    let dir = stash_checked_by(&passing(), 30);
    let stash = std::fs::read_to_string(dir.path().join(STASH_PATH)).unwrap();
    write_file(
        dir.path(),
        ".sorcerer/spellbook/sequences/other.toml",
        &stash.replace("name    = \"Stash\"", "name    = \"Other\""),
    );
    let wired = wired_at(dir.path());
    check_step(&wired, 2).unwrap();
    let kept = &record_of(dir.path()).checks["stash"]["stow"];
    assert_eq!(kept.command, passing());
    assert_eq!(checklist_with(&wired, "Workout").steps[1].status, "done");
    // the same generator in another sequence has not run its check
    assert_eq!(
        statuses(&checklist_in(&wired, "other", "Workout"))[1],
        ("partial", vec!["check not run".to_string()])
    );

    let check = toml::Value::Array(
        shell_words("echo other", "echo other")
            .into_iter()
            .map(toml::Value::String)
            .collect(),
    );
    let passing_check =
        toml::Value::Array(passing().into_iter().map(toml::Value::String).collect());
    write_file(
        dir.path(),
        STASH_PATH,
        &stash.replace(&passing_check.to_string(), &check.to_string()),
    );
    let wired = wired_at(dir.path());
    assert_eq!(
        statuses(&checklist_with(&wired, "Workout"))[1],
        ("partial", vec!["check not run".to_string()])
    );
}

#[test]
fn check_keeps_what_was_written_to_the_record_while_it_ran() {
    let copies_a_record = shell_words(
        &format!("cp record.next {WORKOUT_RECORD}"),
        &format!("Copy-Item record.next {WORKOUT_RECORD} -Force"),
    );
    let dir = stash_checked_by(&copies_a_record, 30);
    let head = "root = \"Workout\"\nfeature = \"workouts\"\n\n[shape]\nlines = []\n\n";
    let peek = "[steps.peek]\nat = \"2026-11-30T19:00:00Z\"\nfiles = [\"peek/workout.txt\"]\n";
    let stow =
        "[steps.stow]\nat = \"2026-11-30T19:05:00Z\"\nfiles = [\"stow/workouts/workout.txt\"]\n";
    write_file(dir.path(), WORKOUT_RECORD, &format!("{head}{peek}"));
    write_file(dir.path(), "record.next", &format!("{head}{peek}\n{stow}"));
    let wired = wired_at(dir.path());
    check_step(&wired, 2).unwrap();
    let record = record_of(dir.path());
    assert!(record.steps.contains_key("stow"), "{record:?}");
    assert!(record.steps.contains_key("peek"), "{record:?}");
    assert_eq!(record.checks["stash"]["stow"].result, CheckResult::Passed);
}

#[test]
fn files_changed_while_the_check_ran_are_not_kept() {
    let edits_a_covered_file = shell_words(
        &format!("cp stow.next {STOW_FILE}"),
        &format!("Copy-Item stow.next {STOW_FILE} -Force"),
    );
    let dir = stash_checked_by(&edits_a_covered_file, 30);
    write_file(dir.path(), "stow.next", "workouts: id, name\n");
    let wired = wired_at(dir.path());
    let stop = check_step(&wired, 2).unwrap_err();
    assert_eq!(
        stop,
        CheckStop::FilesChanged(format!(
            "files changed while the check ran ({STOW_FILE}): run it again"
        ))
    );
    assert!(!dir.path().join(WORKOUT_RECORD).exists());
}

/// The id a check's script wrote to `child.pid`, waiting up to 30 seconds.
fn child_pid_in(dir: &Path) -> u32 {
    for _ in 0..300 {
        if let Ok(pid) = std::fs::read_to_string(dir.join("child.pid"))
            .unwrap_or_default()
            .trim()
            .parse()
        {
            return pid;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    panic!("the check never wrote its child's id");
}

fn gone_soon(pid: u32) -> bool {
    (0..100).any(|_| {
        if is_running(pid) {
            std::thread::sleep(std::time::Duration::from_millis(100));
            false
        } else {
            true
        }
    })
}

#[test]
fn programs_a_check_leaves_behind_are_stopped_when_it_ends() {
    let leaves_a_child = shell_words(
        "sleep 30 >/dev/null 2>&1 & echo $! > child.pid",
        "$c = Start-Process ping -ArgumentList '-n','60','127.0.0.1' -PassThru -WindowStyle Hidden; \
         Set-Content -Path child.pid -Value $c.Id",
    );
    let dir = stash_checked_by(&leaves_a_child, 30);
    let wired = wired_at(dir.path());
    let ran = check_step(&wired, 2).unwrap();
    assert_eq!(ran.result, CheckResult::Passed, "{:?}", ran.output_tail);
    let pid = child_pid_in(dir.path());
    assert!(gone_soon(pid), "the child {pid} outlived its check");
}

#[test]
fn stopping_the_running_checks_ends_them_and_their_children() {
    let dir = tempfile::TempDir::new().unwrap();
    let starts_a_child = shell_words(
        "sleep 30 & echo $! > child.pid; wait",
        "$c = Start-Process ping -ArgumentList '-n','60','127.0.0.1' -PassThru -WindowStyle Hidden; \
         Set-Content -Path child.pid -Value $c.Id; Wait-Process -Id $c.Id",
    );
    let running = RunningChecks::default();
    let runner = ProcessCheckRunner {
        running: running.clone(),
    };
    let at = dir.path().to_path_buf();
    let started = std::time::Instant::now();
    let check = std::thread::spawn(move || {
        runner.run(&starts_a_child, &at, std::time::Duration::from_secs(600))
    });
    let pid = child_pid_in(dir.path());
    running.stop_all();
    let ran = check.join().unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(30));
    assert_eq!(ran.result, CheckResult::Failed);
    assert!(gone_soon(pid), "the child {pid} outlived the stop");
}

#[test]
fn a_changed_check_command_needs_trust_again() {
    let dir = stash_checked_by(&["make".to_string(), "test".to_string()], 30);
    let home = tempfile::TempDir::new().unwrap();
    let list = TrustList::at(home.path());
    assert_eq!(
        checks_trusted(Some(&list), &vendored_project(dir.path())),
        Trusted::No
    );
    trust_checks(&list, &vendored_project(dir.path())).unwrap();
    assert_eq!(
        checks_trusted(Some(&list), &vendored_project(dir.path())),
        Trusted::Yes
    );
    let stash = std::fs::read_to_string(dir.path().join(STASH_PATH)).unwrap();
    write_file(
        dir.path(),
        STASH_PATH,
        &stash.replace("\"test\"", "\"install\""),
    );
    assert_eq!(
        checks_trusted(Some(&list), &vendored_project(dir.path())),
        Trusted::No
    );
}

// ---- a step is done when every pick is made or left out ----

const USES_PATH: &str = ".sorcerer/spellbook/sequences/uses.toml";
const USES_TOML: &str = r#"name    = "Uses"
summary = "The use cases of a root"
over    = "roots"
input   = "root"

[[steps]]
name      = "Verbs"
generator = "verbs"
done      = { exists = ["verbs/{= root_feature =}/find.txt"], picks = "methods" }
"#;

fn uses_project() -> tempfile::TempDir {
    let dir = model_project_with_verbs();
    write_file(dir.path(), USES_PATH, USES_TOML);
    write_file(dir.path(), "verbs/workouts/find.txt", "find\n");
    dir
}

#[test]
fn step_partial_names_new_methods() {
    let dir = uses_project();
    let wired = wired_at(dir.path());
    let checklist = checklist_in(&wired, "uses", "Workout");
    assert_eq!(
        statuses(&checklist)[0],
        (
            "partial",
            vec!["add_entry new".to_string(), "log_set new".to_string()]
        )
    );
}

#[test]
fn left_out_method_does_not_make_the_step_partial() {
    let dir = uses_project();
    write_file(
        dir.path(),
        WORKOUT_RECORD_PATH,
        &workout_record_with("[choices.methods]\nleft_out = [\"add_entry\"]\n"),
    );
    write_file(dir.path(), "verbs/workouts/log_set.txt", "made\n");
    let wired = wired_at(dir.path());
    let checklist = checklist_in(&wired, "uses", "Workout");
    assert_eq!(statuses(&checklist)[0], ("done", Vec::<String>::new()));
}

#[test]
fn done_picks_names_a_picks_input_of_the_steps_generator() {
    let dir = uses_project();
    write_file(
        dir.path(),
        USES_PATH,
        &USES_TOML.replace("picks = \"methods\"", "picks = \"writes\""),
    );
    let wired = wired_at(dir.path());
    let problem = wired.sequences.named("uses").unwrap().unwrap_err();
    assert!(
        problem.to_string().ends_with(
            "done.picks = \"writes\": generator `verbs` has no picks input of that name"
        ),
        "{problem}"
    );
}

// A step done by hand, and the generator that starts a new root (design §6.4).

/// The hand stash's sequence file, with its check filled.
fn hand_stash_text() -> String {
    let dir = model_project_with_hand_stash(&passing());
    std::fs::read_to_string(dir.path().join(STASH_PATH)).unwrap()
}

#[test]
fn a_step_without_a_generator_is_done_by_hand() {
    let dir = model_project_with_hand_stash(&passing());
    write_file(dir.path(), WORKOUT_TEST_FILE, "// tests\n");
    let wired = wired_at(dir.path());
    let stash = wired.sequences.named("stash").unwrap().unwrap();
    assert_eq!(stash.steps[0].key, "domain-model");
    assert_eq!(stash.steps[0].generator, None);
    assert_eq!(stash.steps[1].key, "peek");
    assert_eq!(stash.steps[1].generator.as_deref(), Some("peek"));

    let before = checklist_with(&wired, "Workout");
    assert_eq!(
        statuses(&before)[0],
        ("partial", vec!["check not run".to_string()])
    );
    assert_eq!(before.steps[0].key, "domain-model");
    assert_eq!(before.steps[0].generator, None);
    check_step(&wired, 1).unwrap();
    let after = checklist_with(&wired, "Workout");
    assert_eq!(statuses(&after)[0], ("done", vec![]));
    assert_eq!(after.steps[1].status, "not started");
}

#[test]
fn a_hand_step_needs_an_id() {
    let said = refusal_of(&hand_stash_text().replace("id      = \"domain-model\"\n", ""));
    assert!(
        said.contains(
            "[[steps]] 1 (Domain model): a step names its generator, or, done by hand, its id"
        ),
        "{said}"
    );
    let said = refusal_of(&hand_stash_text().replace(
        "id      = \"domain-model\"",
        "id      = \"domain-model\"\ngenerator = \"peek\"",
    ));
    assert!(
        said.contains("[[steps]] 1 (Domain model): a step names its generator or its id, not both"),
        "{said}"
    );
}

#[test]
fn two_steps_with_one_key_are_refused() {
    let said = refusal_of(&hand_stash_text().replace("\"domain-model\"", "\"peek\""));
    assert!(
        said.contains("[[steps]] 2 (Peek): `peek` is already step 1"),
        "{said}"
    );
}

#[test]
fn the_sequence_names_its_start() {
    let dir = model_project_with_hand_stash(&passing());
    let wired = wired_at(dir.path());
    let stash = wired.sequences.named("stash").unwrap().unwrap();
    assert_eq!(stash.start.as_deref(), Some("peek"));

    let said = refusal_of(&hand_stash_text().replace("start   = \"peek\"", "start = \"pek\""));
    assert!(
        said.contains("start = \"pek\": the project has no generator `pek`"),
        "{said}"
    );
    let plain = model_project_with_stash();
    let stash = wired_at(plain.path())
        .sequences
        .named("stash")
        .unwrap()
        .unwrap();
    assert_eq!(stash.start, None);
}

#[test]
fn a_hand_steps_check_is_kept_under_its_id() {
    let dir = model_project_with_hand_stash(&passing());
    write_file(dir.path(), WORKOUT_TEST_FILE, "// tests\n");
    let wired = wired_at(dir.path());
    check_step(&wired, 1).unwrap();
    let record = record_of(dir.path());
    assert_eq!(
        record.checks["stash"]["domain-model"].result,
        CheckResult::Passed
    );
    let written = std::fs::read_to_string(dir.path().join(WORKOUT_RECORD)).unwrap();
    assert!(written.contains("[checks.stash.domain-model]"), "{written}");
}

#[test]
fn hand_written_root_without_tests_reads_missing() {
    let dir = model_project_with_hand_stash(&passing());
    let checklist = checklist_of(dir.path(), "Workout");
    assert_eq!(checklist.steps[0].status, "partial");
    assert_eq!(
        checklist.steps[0].notes[0],
        "missing src/features/workouts/domain/workout_test.rs"
    );
}

#[test]
fn a_start_and_a_step_say_their_place() {
    let dir = model_project_with_begin();
    let wired = wired_at(dir.path());
    let loaded: Vec<Sequence> = wired
        .sequences
        .all()
        .into_iter()
        .filter_map(Result::ok)
        .collect();
    let sequences: Vec<&Sequence> = loaded.iter().collect();
    assert_eq!(
        in_sequence_text(&sequences, "begin").as_deref(),
        Some("starts Stash (2 steps)")
    );
    assert_eq!(
        in_sequence_text(&sequences, "stow").as_deref(),
        Some("Stash step 2")
    );
    assert_eq!(
        in_sequence_text(&sequences, "peek").as_deref(),
        Some("Stash step 1")
    );
    assert_eq!(in_sequence_text(&sequences, "elsewhere"), None);
    assert_eq!(
        start_note_text(&sequences, "begin").as_deref(),
        Some("This starts Stash: 2 steps. After this: Peek, then Stow.")
    );
    assert_eq!(start_note_text(&sequences, "stow"), None);
    assert_eq!(
        begun_text("Stash", 2, "Routine", "Peek"),
        "Routine starts Stash (2 steps). Next: Peek."
    );
}

#[test]
fn a_one_step_sequence_says_step_not_steps() {
    let dir = model_project_with_begin();
    let one = STASH_TOML
        .replace(
            "input   = \"root\"\n",
            "input   = \"root\"\nstart   = \"begin\"\n",
        )
        .split("[[steps]]")
        .take(2)
        .collect::<Vec<_>>()
        .join("[[steps]]");
    write_file(dir.path(), STASH_PATH, &one);
    let wired = wired_at(dir.path());
    let loaded: Vec<Sequence> = wired
        .sequences
        .all()
        .into_iter()
        .filter_map(Result::ok)
        .collect();
    let sequences: Vec<&Sequence> = loaded.iter().collect();
    assert_eq!(sequences.len(), 1);
    assert_eq!(
        in_sequence_text(&sequences, "begin").as_deref(),
        Some("starts Stash (1 step)")
    );
    assert_eq!(
        start_note_text(&sequences, "begin").as_deref(),
        Some("This starts Stash: 1 step. After this: Peek.")
    );
    assert_eq!(
        begun_text("Stash", 1, "Routine", "Peek"),
        "Routine starts Stash (1 step). Next: Peek."
    );
}
