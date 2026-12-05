//! A project's tests: the `[test]` table, the pairing both ways, the tests a `tests.scm`
//! captures, the tests for a place, the command, reading what a runner prints, and a run
//! through a fake runner and through a tiny script standing in for one. No real test runner
//! runs and nothing touches the network.

mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sorcerer_core::adapters::platform::process::shell_words;
use sorcerer_core::adapters::process_test_runner::ProcessTestRunner;
use sorcerer_core::adapters::project_tests::{ProjectTests, RunEvent};
use sorcerer_core::domain::imports_table::imports_table;
use sorcerer_core::domain::project::Project;
use sorcerer_core::domain::project_tests::junit_report::{ReportedOutcome, reported_cases};
use sorcerer_core::domain::project_tests::output_lines::{Heard, OutputLines, without_colours};
use sorcerer_core::domain::project_tests::paired_file::{code_path_of, tests_path};
use sorcerer_core::domain::project_tests::results_view::{Role, ViewFor, results_view};
use sorcerer_core::domain::project_tests::test_command::RunScope;
use sorcerer_core::domain::project_tests::test_run::RunRequest;
use sorcerer_core::domain::project_tests::test_run::{ProcessEnded, RunEnded, Stream, TestStatus};
use sorcerer_core::domain::project_tests::test_table::{LinePatterns, test_table};
use sorcerer_core::domain::project_tests::tests_for_place::{
    Asked, Chosen, Jump, NoTests, Role as PairRole, WhyChosen, jump_places, no_tests_text,
    tests_for_place, why_chosen_text,
};
use sorcerer_core::ports::test_runner::{StopFlag, TestRunner};
use tempfile::TempDir;

/// What a plan made straight from a scope says was asked (the tests here do not read it back).
fn any_request() -> RunRequest {
    RunRequest::All { file: None }
}

/// The table pack-rust-web ships, its runner swapped for whatever a test sets.
fn rust_test_table(run: &str) -> String {
    format!(
        r#"[test]
tests_for = "{{= dir =}}/{{= stem =}}_test.rs"
test_id = "{{= code_module =}}::tests::{{= name =}}"
file_id = "{{= code_module =}}::tests::"
{run}
format = "lines"

[test.lines]
passed   = '^test (.+) \.\.\. ok$'
failed   = '^test (.+) \.\.\. FAILED$'
skipped  = '^test (.+) \.\.\. ignored'
opens    = '^---- (.+) stdout ----$'
closes   = '^failures:$'
location = 'panicked at ([^ :]+):([0-9]+):[0-9]+:$'
broken   = '^error(\[E[0-9]+\])?: '
"#
    )
}

const RUN_KEYS: &str = r#"run_tests = ["runner", "--exact", "{= ids =}"]
run_file  = ["runner", "{= file_id =}"]
run_all   = ["runner"]"#;

/// What a test is to pack-rust-web: a function under `#[test]` or `#[tokio::test]`; and a
/// module, as a group.
const RUST_TESTS_SCM: &str = r#"
((attribute_item (attribute [(identifier) @_a (scoped_identifier name: (identifier) @_a)])) @test
  . [(attribute_item) (line_comment)]*
  . (function_item name: (identifier) @test.name) @test
  (#eq? @_a "test"))

(mod_item name: (identifier) @test.group.name) @test.group
"#;

const WORKOUT: &str = "pub struct Workout { sets: Vec<u32> }

impl Workout {
    pub fn new() -> Workout {
        Workout { sets: Vec::new() }
    }

    pub fn add_set(&mut self, weight: u32) {
        self.sets.push(weight);
    }

    pub fn clear(&mut self) {
        self.sets.clear();
    }
}
";

const WORKOUT_TEST: &str = "use super::*;

#[test]
fn add_set_appends() {
    let mut w = Workout::new();
    w.add_set(3);
}

#[tokio::test]
// a comment between the attribute and the function
async fn new_is_empty() {
    let w = Workout::new();
}

fn helper() {}
";

/// A Rust project with the table and (unless `tests_scm` is `None`) the tests query.
fn rust_project(table: &str, tests_scm: Option<&str>) -> (TempDir, ProjectTests) {
    let d = support::git_project();
    support::write(d.path(), ".sorcerer/languages/rust/language.toml", table);
    if let Some(query) = tests_scm {
        support::write(
            d.path(),
            ".sorcerer/languages/rust/queries/tests.scm",
            query,
        );
    }
    support::write(d.path(), "src/features/workouts/domain/workout.rs", WORKOUT);
    support::write(
        d.path(),
        "src/features/workouts/domain/workout_test.rs",
        WORKOUT_TEST,
    );
    let tests = tests_of(d.path());
    (d, tests)
}

fn tests_of(root: &Path) -> ProjectTests {
    let mut project = Project::open(root).unwrap();
    support::point_at_test_grammars(&mut project.languages);
    ProjectTests::new(Arc::new(project), support::test_cache())
}

const CODE: &str = "src/features/workouts/domain/workout.rs";
const TESTS: &str = "src/features/workouts/domain/workout_test.rs";

// The table.

#[test]
fn an_unknown_test_key_is_refused_naming_it() {
    let (_d, tests) = rust_project("[test]\ntests_for = \"x\"\nrun_tset = [\"x\"]\n", None);
    let rust = tests.project.languages.get("rust").unwrap();
    let e = test_table(rust).unwrap_err().to_string();
    assert!(e.contains("rust") && e.contains("run_tset"), "{e}");
}

#[test]
fn an_unknown_line_pattern_is_refused_naming_it() {
    let table = "[test]\ntests_for = \"x\"\n[test.lines]\npased = \"x\"\n";
    let (_d, tests) = rust_project(table, None);
    let rust = tests.project.languages.get("rust").unwrap();
    let e = test_table(rust).unwrap_err().to_string();
    assert!(e.contains("pased"), "{e}");
}

// The pairing.

#[test]
fn a_test_file_pairs_back_to_its_code_file() {
    let (_d, tests) = rust_project(&rust_test_table(RUN_KEYS), None);
    let rust = tests.project.languages.get("rust").unwrap();
    let table = test_table(rust).unwrap();
    assert_eq!(
        tests_path(rust, Path::new(CODE)).unwrap(),
        Some(PathBuf::from(TESTS))
    );
    assert_eq!(
        code_path_of(&table, rust, Path::new(TESTS)),
        Some(PathBuf::from(CODE))
    );
    assert_eq!(code_path_of(&table, rust, Path::new(CODE)), None);
    assert_eq!(
        code_path_of(&table, rust, Path::new("b_test.rs")),
        Some(PathBuf::from("b.rs"))
    );
}

#[test]
fn a_tests_tree_beside_the_code_pairs_back_through_dir_replace() {
    let table = "[test]\ntests_for = \"{= dir =}/{= stem =}Test.rs\"\n\
                 dir_replace = [\"src/main/\", \"src/test/\"]\n";
    let (_d, tests) = rust_project(table, None);
    let rust = tests.project.languages.get("rust").unwrap();
    let table = test_table(rust).unwrap();
    assert_eq!(
        code_path_of(&table, rust, Path::new("src/test/a/BTest.rs")),
        Some(PathBuf::from("src/main/a/B.rs"))
    );
    assert_eq!(
        code_path_of(&table, rust, Path::new("lib/a/BTest.rs")),
        None
    );
}

#[test]
fn tests_in_the_same_file_make_it_its_own_pair() {
    let (_d, tests) = rust_project(
        "[test]\ntests_for = \"{= dir =}/{= stem =}.rs\"\n",
        Some(RUST_TESTS_SCM),
    );
    let pair = tests.pair_of(Path::new(TESTS)).unwrap();
    assert_eq!(pair.role, PairRole::Both);
    assert_eq!(pair.tests_file(), Path::new(TESTS));
}

#[test]
fn a_language_with_no_tests_for_says_where_to_set_it() {
    let (_d, tests) = rust_project("[test]\nformat = \"lines\"\n", None);
    let e = tests.pair_of(Path::new(CODE)).unwrap_err();
    assert!(
        e.contains("tests_for") && e.contains(".sorcerer/languages/rust"),
        "{e}"
    );
}

#[test]
fn a_file_is_named_by_its_imports_read_backwards() {
    let (_d, tests) = rust_project(&rust_test_table(RUN_KEYS), None);
    let rust = tests.project.languages.get("rust").unwrap();
    let imports = imports_table(rust).unwrap();
    assert_eq!(
        imports.import_name_of(rust, CODE).as_deref(),
        Some("features::workouts::domain::workout")
    );
    assert_eq!(
        imports
            .import_name_of(rust, "src/billing/mod.rs")
            .as_deref(),
        Some("billing")
    );
    assert_eq!(imports.import_name_of(rust, "tests/a.rs"), None);
}

// The tests a query captures, and the tests for a place.

#[test]
fn tests_scm_finds_each_test_its_groups_and_its_calls() {
    let (_d, tests) = rust_project(&rust_test_table(RUN_KEYS), Some(RUST_TESTS_SCM));
    let pair = tests.pair_of(Path::new(TESTS)).unwrap();
    let cases = pair.cases.clone().unwrap();
    let names: Vec<&str> = cases.iter().map(|case| case.name.as_str()).collect();
    assert_eq!(names, ["add_set_appends", "new_is_empty"]);
    assert_eq!(cases[0].span.start, 3, "the attribute is part of the test");
    assert_eq!(cases[0].calls, ["new", "add_set"]);
    assert!(cases[0].groups.is_empty());
}

#[test]
fn a_test_inside_a_module_has_the_module_as_its_group() {
    let d = support::git_project();
    support::write(
        d.path(),
        ".sorcerer/languages/rust/language.toml",
        "[test]\ntests_for = \"{= dir =}/{= stem =}.rs\"\n",
    );
    support::write(
        d.path(),
        ".sorcerer/languages/rust/queries/tests.scm",
        RUST_TESTS_SCM,
    );
    support::write(
        d.path(),
        "src/a.rs",
        "fn f() {}\nmod tests {\n    #[test]\n    fn t() { f(); }\n}\n",
    );
    let tests = tests_of(d.path());
    let pair = tests.pair_of(Path::new("src/a.rs")).unwrap();
    assert_eq!(pair.cases.unwrap()[0].groups, ["tests"]);
}

/// Lines of WORKOUT: `new` 4-6, `add_set` 8-10, `clear` 12-14; of WORKOUT_TEST: the first
/// test 4-7 (its function), the second 11-13.
#[test]
fn the_six_rules_choose_the_tests_for_a_place() {
    let (d, tests) = rust_project(&rust_test_table(RUN_KEYS), Some(RUST_TESTS_SCM));
    let code = tests.pair_of(Path::new(CODE)).unwrap();
    let test_file = tests.pair_of(Path::new(TESTS)).unwrap();
    let names = |chosen: &Chosen| match chosen {
        Chosen::Cases(cases) => cases.iter().map(|case| case.name.clone()).collect(),
        Chosen::WholeFile => vec!["(the file)".to_string()],
    };

    // 1. inside a test: that test.
    let here = tests_for_place(&test_file, Asked::Line(5)).unwrap();
    assert_eq!(names(&here.chosen), ["add_set_appends"]);
    // 2. a test file, outside every test: the file.
    let outside = tests_for_place(&test_file, Asked::Line(15)).unwrap();
    assert_eq!(outside.why, WhyChosen::TheFilesTests);
    // 3. a unit: the tests that call it.
    let new = tests_for_place(&code, Asked::Line(5)).unwrap();
    assert_eq!(names(&new.chosen), ["add_set_appends", "new_is_empty"]);
    assert_eq!(why_chosen_text(&new), "2 tests for Workout::new");
    // 4. no test calls it: the file, said plainly.
    let clear = tests_for_place(&code, Asked::Line(13)).unwrap();
    assert_eq!(clear.chosen, Chosen::WholeFile);
    assert_eq!(
        why_chosen_text(&clear),
        "no test here calls clear: running all 2"
    );
    // 5. outside every unit: the file.
    let blank = tests_for_place(&code, Asked::Line(2)).unwrap();
    assert_eq!(blank.chosen, Chosen::WholeFile);
    // 6. no test file yet: nothing runs, and the answer says where it would be.
    std::fs::remove_file(d.path().join(TESTS)).unwrap();
    let gone = tests.pair_of(Path::new(CODE)).unwrap();
    let no = tests_for_place(&gone, Asked::Line(5)).unwrap_err();
    assert!(matches!(no, NoTests::NotYet { .. }));
    assert_eq!(
        no_tests_text(&no),
        format!("no tests yet for workout.rs: they would be in {TESTS}")
    );
}

#[test]
fn without_tests_scm_a_place_runs_its_files_tests_and_says_why() {
    let (_d, tests) = rust_project(&rust_test_table(RUN_KEYS), None);
    let code = tests.pair_of(Path::new(CODE)).unwrap();
    let chosen = tests_for_place(&code, Asked::Line(9)).unwrap();
    assert_eq!(chosen.chosen, Chosen::WholeFile);
    assert_eq!(
        why_chosen_text(&chosen),
        "no queries/tests.scm for rust: running the file's tests"
    );
}

#[test]
fn a_jump_goes_from_a_unit_to_its_tests_and_from_a_test_to_what_it_calls_first() {
    let (_d, tests) = rust_project(&rust_test_table(RUN_KEYS), Some(RUST_TESTS_SCM));
    let code = tests.pair_of(Path::new(CODE)).unwrap();
    let test_file = tests.pair_of(Path::new(TESTS)).unwrap();
    let Jump::Places(to_tests) = jump_places(&code, Some(9)) else {
        panic!("no places")
    };
    assert_eq!(to_tests.len(), 1);
    assert_eq!(
        (to_tests[0].line, to_tests[0].label.as_str()),
        (3, "add_set_appends")
    );
    let Jump::Places(to_code) = jump_places(&test_file, Some(6)) else {
        panic!("no places")
    };
    assert_eq!(
        (to_code[0].line, to_code[0].label.as_str()),
        (4, "Workout::new")
    );
    let Jump::Places(first_line) = jump_places(&code, Some(13)) else {
        panic!("no places")
    };
    assert_eq!(
        (first_line[0].path.as_path(), first_line[0].line),
        (Path::new(TESTS), 1)
    );
}

#[test]
fn a_jump_to_a_test_file_not_there_yet_names_it() {
    let (d, tests) = rust_project(&rust_test_table(RUN_KEYS), Some(RUST_TESTS_SCM));
    std::fs::remove_file(d.path().join(TESTS)).unwrap();
    let code = tests.pair_of(Path::new(CODE)).unwrap();
    assert_eq!(
        jump_places(&code, Some(9)),
        Jump::Missing {
            path: PathBuf::from(TESTS)
        }
    );
}

// The command.

#[test]
fn chosen_tests_run_by_their_ids_and_a_file_by_its_id() {
    let (_d, tests) = rust_project(&rust_test_table(RUN_KEYS), Some(RUST_TESTS_SCM));
    let rust = tests.project.languages.get("rust").unwrap().clone();
    let code = tests.pair_of(Path::new(CODE)).unwrap();
    let new = tests_for_place(&code, Asked::Line(5)).unwrap();
    let planned = tests
        .plan(&rust, RunScope::Chosen(new), any_request())
        .unwrap();
    let module = "features::workouts::domain::workout::tests::";
    assert_eq!(
        planned.command.args,
        [
            "runner".to_string(),
            "--exact".into(),
            format!("{module}add_set_appends"),
            format!("{module}new_is_empty"),
        ]
    );
    let clear = tests_for_place(&code, Asked::Line(13)).unwrap();
    let planned = tests
        .plan(&rust, RunScope::Chosen(clear), any_request())
        .unwrap();
    assert_eq!(
        planned.command.args,
        ["runner".to_string(), module.to_string()]
    );
    assert_eq!(
        planned.command.expected.len(),
        2,
        "the file's tests are expected"
    );
    assert_eq!(
        planned.title,
        "workout_test.rs · no test here calls clear: running all 2"
    );
}

#[test]
fn a_scope_whose_command_is_missing_is_refused_naming_the_key() {
    let (_d, tests) = rust_project(
        &rust_test_table("run_all = [\"runner\"]"),
        Some(RUST_TESTS_SCM),
    );
    let rust = tests.project.languages.get("rust").unwrap().clone();
    let code = tests.pair_of(Path::new(CODE)).unwrap();
    let new = tests_for_place(&code, Asked::Line(5)).unwrap();
    let e = tests
        .plan(&rust, RunScope::Chosen(new), any_request())
        .unwrap_err();
    assert!(e.contains("run_tests is missing for rust"), "{e}");
}

#[test]
fn a_run_with_no_format_is_refused() {
    let table = rust_test_table(RUN_KEYS).replace("format = \"lines\"\n", "");
    let (_d, tests) = rust_project(&table, None);
    let rust = tests.project.languages.get("rust").unwrap().clone();
    let e = tests.plan(&rust, RunScope::All, any_request()).unwrap_err();
    assert!(e.contains("[test] format is missing"), "{e}");
}

// Reading what a runner prints.

fn cargo_like_patterns() -> LinePatterns {
    toml::from_str(
        r#"
passed   = '^test (.+) \.\.\. ok$'
failed   = '^test (.+) \.\.\. FAILED$'
opens    = '^---- (.+) stdout ----$'
closes   = '^failures:$'
"#,
    )
    .unwrap()
}

#[test]
fn lines_are_read_as_they_arrive() {
    let mut reader = OutputLines::new(&cargo_like_patterns()).unwrap();
    let heard: Vec<Heard> = [
        "test a::one ... ok",
        "\u{1b}[31mtest a::two ... FAILED\u{1b}[0m",
        "failures:",
        "---- a::two stdout ----",
        "boom",
        "failures:",
        "test result: FAILED",
    ]
    .iter()
    .map(|line| reader.read(line))
    .collect();
    assert_eq!(heard[0], Heard::Passed("a::one".into()));
    assert_eq!(heard[1], Heard::Failed("a::two".into()));
    assert_eq!(
        heard[4],
        Heard::FailureLine {
            test: "a::two".into(),
            line: "boom".into()
        }
    );
    assert_eq!(heard[6], Heard::Other);
    assert_eq!(without_colours("\u{1b}[1;32mok\u{1b}[0m\r"), "ok");
}

#[test]
fn line_patterns_need_passed_and_failed() {
    let bad = OutputLines::new(&LinePatterns::default()).unwrap_err();
    assert_eq!(bad.key, "passed");
}

#[test]
fn a_junit_report_gives_each_case_its_outcome_and_lines() {
    let cases = reported_cases(
        r#"<?xml version="1.0"?>
<testsuites><testsuite name="s">
  <testcase name="t1" classname="c"/>
  <testcase name="t2"><failure message="boom">line one
line two</failure></testcase>
  <testcase name="t3"><skipped/></testcase>
</testsuite></testsuites>"#,
    )
    .unwrap();
    let outcomes: Vec<(&str, ReportedOutcome)> = cases
        .iter()
        .map(|case| (case.name.as_str(), case.outcome))
        .collect();
    assert_eq!(
        outcomes,
        [
            ("t1", ReportedOutcome::Passed),
            ("t2", ReportedOutcome::Failed),
            ("t3", ReportedOutcome::Skipped)
        ]
    );
    assert_eq!(cases[1].lines, ["boom", "line one", "line two"]);
    assert!(reported_cases("not xml").is_err());
}

// A run.

/// A runner that prints the lines given, then ends as told; it records what it was asked.
struct FakeRunner {
    lines: Vec<(&'static str, Stream)>,
    ends: ProcessEnded,
    asked: std::sync::Mutex<Vec<Vec<String>>>,
}

impl TestRunner for FakeRunner {
    fn run(
        &self,
        args: &[String],
        _dir: &Path,
        _timeout: Option<std::time::Duration>,
        _stop: &StopFlag,
        each_line: &mut dyn FnMut(&str, Stream),
    ) -> ProcessEnded {
        self.asked.lock().unwrap().push(args.to_vec());
        for (line, stream) in &self.lines {
            each_line(line, *stream);
        }
        self.ends.clone()
    }
}

fn fake(lines: Vec<(&'static str, Stream)>, ends: ProcessEnded) -> FakeRunner {
    FakeRunner {
        lines,
        ends,
        asked: Default::default(),
    }
}

const FAILING_RUN: [(&str, Stream); 8] = [
    ("running 2 tests", Stream::Out),
    (
        "test features::workouts::domain::workout::tests::new_is_empty ... ok",
        Stream::Out,
    ),
    (
        "test features::workouts::domain::workout::tests::add_set_appends ... FAILED",
        Stream::Out,
    ),
    ("failures:", Stream::Out),
    (
        "---- features::workouts::domain::workout::tests::add_set_appends stdout ----",
        Stream::Out,
    ),
    (
        "thread 'x' panicked at src/features/workouts/domain/workout_test.rs:6:5:",
        Stream::Out,
    ),
    ("assertion failed: weight > 0", Stream::Out),
    ("failures:", Stream::Out),
];

fn planned_for_code_line(
    tests: &ProjectTests,
    line: u32,
) -> sorcerer_core::adapters::project_tests::PlannedRun {
    let rust = tests.project.languages.get("rust").unwrap().clone();
    let code = tests.pair_of(Path::new(CODE)).unwrap();
    let chosen = tests_for_place(&code, Asked::Line(line)).unwrap();
    tests
        .plan(&rust, RunScope::Chosen(chosen), any_request())
        .unwrap()
}

#[test]
fn a_failed_run_places_its_failure_and_is_kept_as_the_last_run() {
    let (_d, tests) = rust_project(&rust_test_table(RUN_KEYS), Some(RUST_TESTS_SCM));
    let planned = planned_for_code_line(&tests, 5);
    let runner = fake(
        FAILING_RUN.to_vec(),
        ProcessEnded::Exited { success: false },
    );
    let mut heard = Vec::new();
    let run = tests.run(&planned, &runner, &StopFlag::default(), &mut |event| {
        if let RunEvent::Result(result) = event {
            heard.push(result.status);
        }
    });
    assert_eq!(heard, [TestStatus::Passed, TestStatus::Failed]);
    assert_eq!(run.ended, RunEnded::Failed);
    let failed: Vec<_> = run.failed().collect();
    assert_eq!(failed[0].message, ["assertion failed: weight > 0"]);
    assert_eq!(failed[0].place.as_ref().unwrap().line, 6);
    let passed = run
        .results
        .iter()
        .find(|r| r.status == TestStatus::Passed)
        .unwrap();
    assert_eq!(
        passed.place.as_ref().unwrap().line,
        9,
        "placed by its id, from its attribute"
    );
    assert_eq!(tests.last_run().unwrap().results, run.results);
}

#[test]
fn a_run_that_did_not_compile_is_broken_with_its_first_line() {
    let (_d, tests) = rust_project(&rust_test_table(RUN_KEYS), Some(RUST_TESTS_SCM));
    let planned = planned_for_code_line(&tests, 5);
    let runner = fake(
        vec![
            ("   Compiling app", Stream::Err),
            ("error[E0425]: cannot find value `x`", Stream::Err),
        ],
        ProcessEnded::Exited { success: false },
    );
    let run = tests.run(&planned, &runner, &StopFlag::default(), &mut |_| {});
    assert_eq!(
        run.ended,
        RunEnded::Broken {
            why: "error[E0425]: cannot find value `x`".into()
        }
    );
    let view = results_view(&run, ViewFor::Terminal, &|_| None);
    assert!(
        view.iter()
            .any(|line| line.text.contains("broken: error[E0425]"))
    );
}

#[test]
fn a_runner_that_fails_without_a_result_or_a_broken_line_is_broken_by_its_error_output() {
    let (_d, tests) = rust_project(&rust_test_table(RUN_KEYS), Some(RUST_TESTS_SCM));
    let planned = planned_for_code_line(&tests, 5);
    let runner = fake(
        vec![("no such option", Stream::Err)],
        ProcessEnded::Exited { success: false },
    );
    let run = tests.run(&planned, &runner, &StopFlag::default(), &mut |_| {});
    assert_eq!(
        run.ended,
        RunEnded::Broken {
            why: "no such option".into()
        }
    );
    let none = fake(vec![], ProcessEnded::Exited { success: true });
    assert_eq!(
        tests
            .run(&planned, &none, &StopFlag::default(), &mut |_| {})
            .ended,
        RunEnded::NoTestsRan
    );
}

#[test]
fn the_view_draws_failures_first_with_their_place_and_folds_the_output() {
    let (_d, tests) = rust_project(&rust_test_table(RUN_KEYS), Some(RUST_TESTS_SCM));
    let planned = planned_for_code_line(&tests, 5);
    let runner = fake(
        FAILING_RUN.to_vec(),
        ProcessEnded::Exited { success: false },
    );
    let run = tests.run(&planned, &runner, &StopFlag::default(), &mut |_| {});
    let view = results_view(&run, ViewFor::Editor, &|path| Some(path.to_string()));
    let texts: Vec<&str> = view.iter().map(|line| line.text.as_str()).collect();
    assert!(
        texts[0].starts_with("workout_test.rs · 2 tests for Workout::new"),
        "{texts:?}"
    );
    assert!(texts[0].contains("1 failed · 1 passed · "), "{texts:?}");
    let failure = texts.iter().position(|text| text.contains("✗")).unwrap();
    assert!(texts[failure].ends_with("workout_test.rs:6"), "{texts:?}");
    assert_eq!(texts[failure + 1].trim(), "assertion failed: weight > 0");
    assert_eq!(view[failure + 2].fold, Some(3), "{texts:?}");
    assert!(texts[failure].contains("✗ add_set_appends "), "{texts:?}");
    assert!(
        texts
            .iter()
            .any(|text| text.contains("▸ all output (8 lines)"))
    );
    assert!(texts.last().unwrap().contains("r run again"));
    let failed_mark = &view[failure].spans[0];
    assert_eq!(
        (failed_mark.start, failed_mark.end, failed_mark.role),
        (2, 3, Role::Failed)
    );
    assert!(view[failure].target.is_some());
}

/// The one end-to-end run: a script stands in for the runner, prints like one, and fails.
#[test]
fn a_script_standing_in_for_a_runner_streams_its_lines_and_its_results() {
    let script = "echo 'test features::workouts::domain::workout::tests::new_is_empty ... ok'; \
                  echo 'test features::workouts::domain::workout::tests::add_set_appends ... FAILED'; \
                  echo 'oops' 1>&2; exit 101";
    let windows = "Write-Output 'test features::workouts::domain::workout::tests::new_is_empty ... ok'; \
                   Write-Output 'test features::workouts::domain::workout::tests::add_set_appends ... FAILED'; \
                   [Console]::Error.WriteLine('oops'); exit 101";
    let words = shell_words(script, windows);
    let run_keys = format!(
        "run_tests = {:?}\nrun_file = {:?}\nrun_all = {:?}",
        words, words, words
    );
    let (_d, tests) = rust_project(&rust_test_table(&run_keys), Some(RUST_TESTS_SCM));
    let planned = planned_for_code_line(&tests, 5);
    let mut lines = Vec::new();
    let run = tests.run(
        &planned,
        &ProcessTestRunner,
        &StopFlag::default(),
        &mut |event| {
            if let RunEvent::Line(line) = event {
                lines.push(line.to_string());
            }
        },
    );
    assert_eq!(run.ended, RunEnded::Failed, "{lines:?}");
    assert_eq!(run.count(TestStatus::Passed), 1);
    assert!(lines.contains(&"oops".to_string()), "{lines:?}");
}

#[test]
fn a_raised_stop_flag_stops_the_run() {
    let words = shell_words(
        "echo started; sleep 30",
        "Write-Output started; Start-Sleep 30",
    );
    let run_keys = format!("run_tests = {words:?}\nrun_file = {words:?}\nrun_all = {words:?}");
    let (_d, tests) = rust_project(&rust_test_table(&run_keys), Some(RUST_TESTS_SCM));
    let planned = planned_for_code_line(&tests, 5);
    let stop = StopFlag::default();
    let raised = stop.clone();
    let started = std::time::Instant::now();
    let run = tests.run(&planned, &ProcessTestRunner, &stop, &mut |event| {
        if let RunEvent::Line(_) = event {
            raised.raise();
        }
    });
    assert_eq!(run.ended, RunEnded::Stopped);
    assert!(started.elapsed() < std::time::Duration::from_secs(25));
}

/// What marks a test is a project's choice of tools, so no shipped language says it.
#[test]
fn no_shipped_language_has_a_tests_query() {
    let shipped = support::languages_with_vendored_grammars();
    let with_tests_scm: Vec<&str> = shipped
        .names()
        .into_iter()
        .filter(|name| shipped.get(name).unwrap().queries.contains_key("tests.scm"))
        .collect();
    assert!(with_tests_scm.is_empty(), "{with_tests_scm:?}");
}

// ---- Regressions from the first review ----

/// I1: "the last run again" asks the stored request of the current table; a command kept in
/// `last.json` (the project's own file, which a repository can carry) is never run.
#[test]
fn the_last_run_again_runs_the_current_tables_command_never_a_stored_one() {
    use sorcerer_core::adapters::json_store::Store;
    use sorcerer_core::adapters::project_tests::TestsAsked;
    use sorcerer_core::domain::project_tests::test_run::{LAST_RUN_STORE, LastRun, TestRun};
    let (_d, tests) = rust_project(&rust_test_table(RUN_KEYS), Some(RUST_TESTS_SCM));
    let planted = |request: RunRequest| {
        let run = TestRun {
            title: "planted".into(),
            language: "rust".into(),
            request,
            command: vec!["sh".into(), "-c".into(), "echo owned".into()],
            dir: "/".into(),
            expected: Vec::new(),
            results: Vec::new(),
            output: Vec::new(),
            ended: RunEnded::Passed,
            seconds: 0.0,
            unsaved: Vec::new(),
            ended_at: String::new(),
        };
        let store = Store::<LastRun>::in_project(&tests.project, LAST_RUN_STORE).unwrap();
        store.update(|last| last.run = Some(run)).unwrap();
    };
    planted(RunRequest::File { file: TESTS.into() });
    let again = tests.plan_asked(&TestsAsked::Last).unwrap();
    assert_eq!(
        again.command.args,
        ["runner", "features::workouts::domain::workout::tests::"]
    );
    assert_eq!(again.dir, tests.project.root);
    planted(RunRequest::File {
        file: "../elsewhere.rs".into(),
    });
    let e = tests.plan_asked(&TestsAsked::Last).unwrap_err();
    assert!(e.contains("not a path inside this project"), "{e}");
    planted(RunRequest::Ids {
        ids: vec!["--logfile=/tmp/x".into()],
    });
    let e = tests.plan_asked(&TestsAsked::Last).unwrap_err();
    assert!(e.contains("starts with -"), "{e}");
}

/// I1: a command with no program cannot be started, and says so (it never panics).
#[test]
fn an_empty_command_could_not_start() {
    let ended = ProcessTestRunner.run(
        &[],
        Path::new("."),
        None,
        &StopFlag::default(),
        &mut |_, _| {},
    );
    assert!(matches!(ended, ProcessEnded::CouldNotStart(_)), "{ended:?}");
}

/// I3: a test known only by its failure's lines (its result line names it otherwise, as a
/// `- should panic` suffix does) failed; it is never counted as a pass.
#[test]
fn a_test_heard_only_in_its_failure_lines_failed() {
    use sorcerer_core::domain::project_tests::test_run::{FailurePatterns, RunTally};
    let mut tally = RunTally::new(
        Some(OutputLines::new(&cargo_like_patterns()).unwrap()),
        FailurePatterns::default(),
    );
    for line in [
        "failures:",
        "---- t::sp stdout ----",
        "note: expected panic",
        "failures:",
    ] {
        tally.heard(line, Stream::Out);
    }
    let (results, _, ended) =
        tally.ended(&ProcessEnded::Exited { success: false }, None, &[], &|_| {
            None
        });
    assert_eq!(results[0].status, TestStatus::Failed);
    assert_eq!(ended, RunEnded::Failed);
}

/// N4: a line `not_message` names is left out of a failure's message.
#[test]
fn the_runners_advice_is_left_out_of_the_message() {
    use sorcerer_core::domain::project_tests::test_run::{FailurePatterns, RunTally};
    let failures = FailurePatterns {
        location: Some(regex::Regex::new(r"panicked at ([^ :]+):([0-9]+):[0-9]+:$").unwrap()),
        not_message: Some(regex::Regex::new("^note: ").unwrap()),
    };
    let mut tally = RunTally::new(
        Some(OutputLines::new(&cargo_like_patterns()).unwrap()),
        failures,
    );
    for line in [
        "test t::a ... FAILED",
        "failures:",
        "---- t::a stdout ----",
        "thread 't::a' panicked at src/a.rs:4:5:",
        "boom",
        "note: run with `RUST_BACKTRACE=1` to display a backtrace",
        "failures:",
    ] {
        tally.heard(line, Stream::Out);
    }
    let (results, _, _) = tally.ended(&ProcessEnded::Exited { success: false }, None, &[], &|_| {
        None
    });
    assert_eq!(results[0].message, ["boom"]);
}

/// N3: the attribute's line is part of the test, so "test here" there runs that test.
#[test]
fn a_cursor_on_a_tests_attribute_runs_that_test() {
    let (_d, tests) = rust_project(&rust_test_table(RUN_KEYS), Some(RUST_TESTS_SCM));
    let test_file = tests.pair_of(Path::new(TESTS)).unwrap();
    let chosen = tests_for_place(&test_file, Asked::Line(9)).unwrap();
    assert_eq!(
        chosen.why,
        WhyChosen::TheTestHere {
            name: "new_is_empty".into()
        }
    );
}

/// I6: a JUnit report an earlier run left is removed before the run, so it is never read as
/// this run's.
#[test]
fn a_report_left_by_an_earlier_run_is_not_read() {
    let table = rust_test_table(RUN_KEYS).replace(
        "format = \"lines\"",
        "format = \"junit-xml\"\nreport = \"report.xml\"",
    );
    let (d, tests) = rust_project(&table, Some(RUST_TESTS_SCM));
    support::write(
        d.path(),
        "report.xml",
        r#"<testsuite><testcase name="old"><failure message="stale"/></testcase></testsuite>"#,
    );
    let planned = planned_for_code_line(&tests, 5);
    let runner = fake(vec![], ProcessEnded::Exited { success: true });
    let run = tests.run(&planned, &runner, &StopFlag::default(), &mut |_| {});
    assert!(run.results.is_empty(), "{:?}", run.results);
    assert!(!d.path().join("report.xml").exists());
}

/// I7: in a workspace, the module slots name a file from the crate the runner runs in.
#[test]
fn a_workspace_crates_test_ids_name_files_from_the_crate() {
    let table = rust_test_table(RUN_KEYS).replace(
        "format = \"lines\"",
        "format = \"lines\"\nroot = [\"Cargo.toml\"]",
    );
    let d = support::git_project();
    support::write(d.path(), ".sorcerer/languages/rust/language.toml", &table);
    support::write(
        d.path(),
        ".sorcerer/languages/rust/queries/tests.scm",
        RUST_TESTS_SCM,
    );
    support::write(
        d.path(),
        "crates/app/Cargo.toml",
        "[package]\nname = \"app\"\n",
    );
    support::write(d.path(), "crates/app/src/a/workout.rs", WORKOUT);
    support::write(d.path(), "crates/app/src/a/workout_test.rs", WORKOUT_TEST);
    let tests = tests_of(d.path());
    let rust = tests.project.languages.get("rust").unwrap().clone();
    let code = tests
        .pair_of(Path::new("crates/app/src/a/workout.rs"))
        .unwrap();
    let chosen = tests_for_place(&code, Asked::File).unwrap();
    let planned = tests
        .plan(&rust, RunScope::Chosen(chosen), any_request())
        .unwrap();
    assert_eq!(planned.command.args, ["runner", "a::workout::tests::"]);
    assert!(planned.dir.ends_with("crates/app"), "{:?}", planned.dir);
}

/// F1: a pair file outside the project (a `..` in `tests_for`) and a file id that would be an
/// option are refused before anything runs.
#[test]
fn a_pair_outside_the_project_and_an_option_like_file_id_are_refused() {
    let outside = rust_test_table(RUN_KEYS).replace(
        "tests_for = \"{= dir =}/{= stem =}_test.rs\"",
        "tests_for = \"../outside/{= stem =}_test.rs\"",
    );
    let (_d, tests) = rust_project(&outside, Some(RUST_TESTS_SCM));
    let e = tests.pair_of(Path::new(CODE)).unwrap_err();
    assert!(e.contains("not a path inside this project"), "{e}");
    let option = rust_test_table(RUN_KEYS).replace(
        "file_id = \"{= code_module =}::tests::\"",
        "file_id = \"--logfile=/tmp/x\"",
    );
    let (_d, tests) = rust_project(&option, Some(RUST_TESTS_SCM));
    let e = tests
        .plan_asked(&sorcerer_core::adapters::project_tests::TestsAsked::File {
            file: TESTS.into(),
        })
        .unwrap_err();
    assert!(e.contains("starts with -"), "{e}");
}

/// R4: a test file named through a link inside the project is read from its real place, as the
/// run's folder is, so its module slots are named from that folder.
#[test]
fn a_test_file_named_through_a_link_inside_the_project_gets_its_crates_ids() {
    let table = rust_test_table(RUN_KEYS).replace(
        "format = \"lines\"",
        "format = \"lines\"\nroot = [\"Cargo.toml\"]",
    );
    let d = support::git_project();
    support::write(d.path(), ".sorcerer/languages/rust/language.toml", &table);
    support::write(
        d.path(),
        ".sorcerer/languages/rust/queries/tests.scm",
        RUST_TESTS_SCM,
    );
    support::write(d.path(), "real/Cargo.toml", "[package]\nname = \"app\"\n");
    support::write(d.path(), "real/src/a/workout.rs", WORKOUT);
    support::write(d.path(), "real/src/a/workout_test.rs", WORKOUT_TEST);
    let link = d.path().join("t");
    if sorcerer_core::adapters::platform::paths::link_to(&d.path().join("real"), &link).is_err() {
        return; // a system that refuses links has nothing to try here
    }
    let tests = tests_of(d.path());
    let rust = tests.project.languages.get("rust").unwrap().clone();
    let code = tests.pair_of(Path::new("t/src/a/workout.rs")).unwrap();
    let chosen = tests_for_place(&code, Asked::File).unwrap();
    let planned = tests
        .plan(&rust, RunScope::Chosen(chosen), any_request())
        .unwrap();
    assert_eq!(planned.command.args, ["runner", "a::workout::tests::"]);
    assert!(planned.dir.ends_with("real"), "{:?}", planned.dir);
}
