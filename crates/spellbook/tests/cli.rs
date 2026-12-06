//! The command line, on a copy of bistro with the vendored grammars and a fixed clock.

mod support;

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;

use sorcerer_core::adapters::env::MapEnv;
use sorcerer_core::domain::project::Project;
use spellbook::adapters::wiring::{Wired, wired};
use spellbook::cli::main_with;
use support::*;

fn args(rest: &[&str]) -> Vec<OsString> {
    std::iter::once("spellbook")
        .chain(rest.iter().copied())
        .map(OsString::from)
        .collect()
}

/// Runs a command in a directory: the exit code, what it printed and what it said.
fn run(dir: &Path, rest: &[&str]) -> (i32, String, String) {
    let env = MapEnv::default().with_user_dirs(dir);
    run_with_env(dir, &env, rest)
}

fn run_with_env(dir: &Path, env: &MapEnv, rest: &[&str]) -> (i32, String, String) {
    let wire = |mut project: Project| -> sorcerer_core::Result<Wired> {
        point_at_vendored(&mut project.languages);
        wired(project, test_cache(), Arc::new(FixedClock::at_noon()))
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = main_with(args(rest), dir, env, &wire, &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

/// A reader that has gone away, as `| head` does after its first line.
struct ClosedPipe;

impl std::io::Write for ClosedPipe {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::BrokenPipe.into())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_reader_that_hangs_up_ends_the_command_quietly() {
    let dir = bistro_project();
    let env = MapEnv::default().with_user_dirs(dir.path());
    let wire = |mut project: Project| -> sorcerer_core::Result<Wired> {
        point_at_vendored(&mut project.languages);
        wired(project, test_cache(), Arc::new(FixedClock::at_noon()))
    };
    let mut err = Vec::new();
    let code = main_with(
        args(&["list"]),
        dir.path(),
        &env,
        &wire,
        &mut ClosedPipe,
        &mut err,
    );
    assert_eq!(code, 0);
    assert_eq!(String::from_utf8(err).unwrap(), "");
}

const MAIN: &str = "src/bistro/booking/commands/cancel_table.py";

#[test]
fn version_prints_the_name() {
    let dir = tempfile::tempdir().unwrap();
    let (code, out, _) = run(dir.path(), &["--version"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("spellbook "));
}

#[test]
fn list_shows_the_command_generator() {
    let dir = bistro_project();
    let (code, out, err) = run(dir.path(), &["list"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        out,
        "command  A command of a service, with its test  inputs: app, service, command\n"
    );
}

#[test]
fn list_shows_a_broken_generator_as_a_row() {
    let dir = bistro_project();
    write_generator(dir.path(), "broken", "nme = \"x\"\n", &[]);
    let (_, out, _) = run(dir.path(), &["list"]);
    assert!(out.starts_with("! broken"), "{out}");
}

#[test]
fn new_with_plan_writes_nothing_and_shows_three_holes() {
    let dir = bistro_project();
    let (code, out, err) = run(
        dir.path(),
        &["new", "command", "--set", "command=cancel_table", "--plan"],
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.starts_with("command (2 files, 3 holes)\n"), "{out}");
    assert!(
        out.contains(&format!("  field   {MAIN}:10  ident  its first input\n")),
        "{out}"
    );
    assert!(out.contains("handle"), "{out}");
    assert!(
        out.contains("--- src/bistro/booking/commands/cancel_table__test.py"),
        "{out}"
    );
    assert!(out.contains("(a plan: nothing was written)"), "{out}");
    assert!(!dir.path().join(MAIN).exists());
}

#[test]
fn new_writes_two_files_and_says_the_skipped_one() {
    let dir = bistro_project();
    let (code, out, err) = run(
        dir.path(),
        &["new", "command", "--set", "command=cancel_table"],
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.contains(&format!("  + {MAIN}")), "{out}");
    assert!(
        out.contains("  = src/bistro/booking/commands/__init__.py"),
        "{out}"
    );
    assert!(out.contains("(exists, skipped)"), "{out}");
    assert!(
        out.contains("(filled from the inputs: purpose \"Cancel table.\""),
        "{out}"
    );
    assert!(dir.path().join(MAIN).exists());
    assert!(
        dir.path()
            .join(".sorcerer/state/spellbook/generations.jsonl")
            .exists()
    );
}

#[test]
fn new_json_parses_and_names_the_holes() {
    let dir = bistro_project();
    let (code, out, err) = run(
        dir.path(),
        &["new", "command", "--set", "command=cancel_table", "--json"],
    );
    assert_eq!(code, 0, "{err}");
    let report: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["applied"], true);
    assert_eq!(report["written"][0], MAIN);
    let names: Vec<&str> = report["holes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hole| hole["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["field", "type", "handle"]);
    assert_eq!(report["plan"]["files"][1]["status"], "new");
}

#[test]
fn a_missing_input_exits_2_with_label_and_choices() {
    let dir = bistro_project();
    write_file(dir.path(), "src/bistro/kitchen/models/__init__.py", "");
    let (code, out, err) = run(
        dir.path(),
        &["new", "command", "--set", "command=cancel_table"],
    );
    assert_eq!(code, 2);
    assert_eq!(
        err,
        "spellbook: The service it belongs to is missing\n  give it with --set service=VALUE (booking, kitchen)\n"
    );
    assert!(out.is_empty());
    let (code, out, _) = run(
        dir.path(),
        &["new", "command", "--set", "command=x", "--json"],
    );
    assert_eq!(code, 2);
    let stop: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(stop["input"], "service");
    assert_eq!(stop["choices"][1], "kitchen");
}

#[test]
fn a_bad_item_stops_with_the_input_named() {
    let dir = bistro_with_listing();
    let words = [
        "new",
        "listing",
        "--set",
        "model=dish",
        "--set",
        "fields=weight_kg:flaot",
    ];
    let (code, out, err) = run(dir.path(), &words);
    assert_eq!(code, 2);
    assert_eq!(
        err,
        "spellbook: \"flaot\" is not a kind: choose int, ref or text.\n  give it with --set fields=VALUE\n  Write each as name:kind[:target][?], separated by commas.\n"
    );
    assert!(out.is_empty());
    let (code, out, _) = run(dir.path(), &[&words[..], &["--json"]].concat());
    assert_eq!(code, 2);
    let stop: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(stop["input"], "fields");
}

#[test]
fn holes_lists_four_places_then_three() {
    let dir = bistro_project();
    run(
        dir.path(),
        &["new", "command", "--set", "command=cancel_table"],
    );
    let (code, out, _) = run(dir.path(), &["holes"]);
    assert_eq!(code, 0);
    assert!(out.ends_with("4 open holes\n"), "{out}");
    let text = std::fs::read_to_string(dir.path().join(MAIN)).unwrap();
    let filled = text.replace(
        "raise NotImplementedError(\"hole handle: its first case, from the test file beside it\")",
        "return Ok(None)",
    );
    std::fs::write(dir.path().join(MAIN), filled).unwrap();
    let (_, out, _) = run(dir.path(), &["holes"]);
    assert!(out.ends_with("3 open holes\n"), "{out}");
    assert!(!out.contains("handle"), "{out}");
    let (_, out, _) = run(dir.path(), &["holes", MAIN, "--json"]);
    let rows: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 2);
}

#[test]
fn a_hole_whose_file_is_briefly_gone_comes_back_with_it() {
    let dir = bistro_project();
    run(
        dir.path(),
        &["new", "command", "--set", "command=cancel_table"],
    );
    let kept = std::fs::read_to_string(dir.path().join(MAIN)).unwrap();
    std::fs::remove_file(dir.path().join(MAIN)).unwrap();
    let (_, out, _) = run(dir.path(), &["holes"]);
    assert!(out.ends_with("1 open hole\n"), "{out}");
    std::fs::write(dir.path().join(MAIN), kept).unwrap();
    let (_, out, _) = run(dir.path(), &["holes"]);
    assert!(out.ends_with("4 open holes\n"), "{out}");
}

#[test]
fn doctor_says_holes_are_filled_by_hand_without_conjure() {
    let dir = bistro_project();
    let (code, out, err) = run(dir.path(), &["doctor"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("generators   ok    command\n"), "{out}");
    assert!(
        out.contains("holes are filled by hand; install conjure"),
        "{out}"
    );
    assert!(
        out.contains("python (holes: block, expr, ident, type)"),
        "{out}"
    );
    let env = MapEnv::default()
        .with_user_dirs(dir.path())
        .on_path("conjure");
    let (_, out, _) = run_with_env(dir.path(), &env, &["doctor"]);
    assert!(out.contains("holes can be conjured in the editor"), "{out}");
}

#[test]
fn trust_and_revoke_round_trip() {
    let dir = bistro_project();
    let env = MapEnv::default().with_user_dirs(dir.path());
    let (code, out, _) = run_with_env(dir.path(), &env, &["trust"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("trusted: "), "{out}");
    let list = sorcerer_core::adapters::trust_list::TrustList::user(&env).unwrap();
    let root = Project::open(dir.path()).unwrap().root;
    assert!(list.is_trusted(&root));
    let (_, out, _) = run_with_env(dir.path(), &env, &["trust", "--revoke"]);
    assert!(out.starts_with("no longer trusted: "), "{out}");
    assert!(!list.is_trusted(&root));
}

#[test]
fn show_lists_inputs_and_choices() {
    let dir = bistro_project();
    let (code, out, err) = run(dir.path(), &["show", "command"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.starts_with("command (python): Command\n"), "{out}");
    assert!(out.contains("choices now: booking"), "{out}");
    assert!(
        out.contains("handle   block  its first case, from the test file beside it"),
        "{out}"
    );
    assert!(out.contains("examples:\n  spellbook new command"), "{out}");
}

/// The words of the output line that starts with this word.
fn line_starting(out: &str, first: &str) -> Vec<String> {
    out.lines()
        .map(|line| {
            line.split_whitespace()
                .map(String::from)
                .collect::<Vec<_>>()
        })
        .find(|words| words.first().map(String::as_str) == Some(first))
        .unwrap_or_else(|| panic!("no line starting {first} in:\n{out}"))
}

#[test]
fn show_form_prints_labels_controls_and_values() {
    let dir = bistro_with_shape();
    let (code, out, err) = run(
        dir.path(),
        &[
            "show",
            "shape",
            "--form",
            "--set",
            "model=task",
            "--set",
            "fields=title:text",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        line_starting(&out, "Plural")[..3],
        ["Plural", "text", "tasks"]
    );
    // an input with only a prompt is labelled by it
    assert_eq!(
        line_starting(&out, "The")[..4],
        ["The", "look", "menu", "plain"]
    );
    assert_eq!(
        line_starting(&out, "Fields")[..3],
        ["Fields", "rows", "title:text"]
    );
    assert!(
        line_starting(&out, "Feature")
            .join(" ")
            .contains("menu (empty) accounts, billing, or a new name"),
        "{out}"
    );
    assert!(out.contains("help:\n"), "{out}");
    assert!(out.contains("problems:\n  Feature is missing\n"), "{out}");
    assert!(
        out.contains(
            "format:\n  Fields  Write each as name:kind[:extra][?], separated by commas.\n"
        ),
        "{out}"
    );
}

#[test]
fn a_missing_list_input_prints_its_format_line() {
    let dir = bistro_with_fields();
    let (code, _, err) = run(dir.path(), &["new", "table", "--set", "model=task"]);
    assert_eq!(code, 2);
    assert_eq!(
        err,
        "spellbook: Fields is missing\n  give it with --set fields=VALUE\n  Write each as name:kind[:target][:unique][?], separated by commas.\n"
    );
}

#[test]
fn the_comma_text_keeps_working_with_word_flags() {
    let dir = bistro_with_fields();
    let (code, _, err) = run(
        dir.path(),
        &[
            "new",
            "table",
            "--set",
            "model=task",
            "--set",
            "fields=title:text:unique,owner:ref:booking,notes:text?",
        ],
    );
    assert_eq!(code, 0, "{err}");
    let written = std::fs::read_to_string(dir.path().join("src/bistro/task.py")).unwrap();
    assert_eq!(
        written,
        "class Task:\n    title: str  # unique\n    owner: int\n    notes: str | None\n"
    );
}

fn bistro_with_a_sqlite_command() -> tempfile::TempDir {
    let dir = bistro_project();
    use_corpus_rules(dir.path(), "bistro");
    write_file(
        dir.path(),
        "src/bistro/booking/commands/close_table.py",
        "from dataclasses import dataclass\nimport sqlite3\n",
    );
    dir
}

#[test]
fn spellbook_off_in_the_config_stops_every_command_but_doctor() {
    let dir = bistro_with_a_sqlite_command();
    write_file(
        dir.path(),
        ".sorcerer/config.toml",
        "[spellbook]\nenabled = false\n",
    );
    for command in [
        &["check"][..],
        &["list"],
        &["holes"],
        &["new", "command", "--plan"],
    ] {
        let (code, out, err) = run(dir.path(), command);
        assert_eq!(code, 2, "{command:?} {out}{err}");
        assert!(
            err.contains("spellbook is off in this project ([spellbook] enabled = false)"),
            "{err}"
        );
    }
    let (code, _, _) = run(dir.path(), &["doctor"]);
    assert_eq!(code, 0);
}

#[test]
fn check_exits_1_with_an_error_and_0_with_only_warnings() {
    let dir = bistro_with_a_sqlite_command();
    let (code, out, _) = run(dir.path(), &["check"]);
    assert_eq!(code, 1, "{out}");
    assert!(out.starts_with("✗ "), "{out}");
    assert!(out.ends_with("1 blocking finding\n"), "{out}");
    let rules = std::fs::read_to_string(dir.path().join(".sorcerer/spellbook/rules.toml")).unwrap();
    let lenient = rules.replacen(
        "[rules.commands-use-ports]\n",
        "[rules.commands-use-ports]\nseverity = \"warn\"\n",
        1,
    );
    write_file(dir.path(), ".sorcerer/spellbook/rules.toml", &lenient);
    let (code, out, err) = run(dir.path(), &["check"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(
        out.starts_with("! src/bistro/booking/commands/close_table.py:2  commands-use-ports — Commands and queries talk to ports"),
        "{out}"
    );
    assert!(
        out.ends_with("conventions hold (1 finding, none blocking)\n"),
        "{out}"
    );
}

#[test]
fn check_takes_files_as_dot_slash_or_absolute_paths() {
    let dir = bistro_with_a_sqlite_command();
    let close = "src/bistro/booking/commands/close_table.py";
    let absolute = dir.path().join(close).display().to_string();
    for given in [format!("./{close}"), absolute] {
        let (code, out, err) = run(dir.path(), &["check", &given]);
        assert_eq!(code, 1, "{out}{err}");
        assert!(
            out.contains(&format!("{close}:2  commands-use-ports")),
            "{given}: {out}"
        );
    }
    let report =
        std::fs::read_to_string(dir.path().join(".sorcerer/state/spellbook/report.json")).unwrap();
    assert!(!report.contains("\"./"), "{report}");
    let (code, _, err) = run(dir.path(), &["check", "/somewhere/else.py"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("outside the project"), "{err}");
}

#[test]
fn check_with_no_findings_holds_and_with_no_rules_says_so() {
    let dir = bistro_project();
    let (code, out, _) = run(dir.path(), &["check"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("conventions hold (no findings)\n"), "{out}");
    assert!(out.contains("no rules yet"), "{out}");
}

#[test]
fn check_json_is_the_report_with_each_findings_fixes() {
    let dir = bistro_with_a_sqlite_command();
    let (code, out, _) = run(dir.path(), &["check", "--json"]);
    assert_eq!(code, 1);
    let mut printed: serde_json::Value = serde_json::from_str(&out).unwrap();
    // The fixes are offered as the rules are now, so report.json does not keep them.
    for finding in printed["findings"].as_array_mut().unwrap() {
        finding.as_object_mut().unwrap().remove("fixes");
    }
    let saved =
        std::fs::read_to_string(dir.path().join(".sorcerer/state/spellbook/report.json")).unwrap();
    let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(printed, saved["data"]);
    assert_eq!(printed["findings"][0]["line"], 2);
}

#[test]
fn check_texts_checks_what_is_not_on_disk_and_saves_nothing() {
    let dir = bistro_with_a_sqlite_command();
    let close = "src/bistro/booking/commands/close_table.py";
    let open = "src/bistro/booking/commands/open_table.py";
    let asked = serde_json::json!({ "files": [
        { "path": close, "text": "from dataclasses import dataclass\n" },
        { "path": open, "text": "import os\nimport sqlite3\n" },
    ] });
    write_file(dir.path(), "texts.json", &asked.to_string());
    let (code, out, err) = run(dir.path(), &["check", "--texts", "texts.json", "--json"]);
    assert_eq!(code, 1, "{out}{err}");
    let printed: serde_json::Value = serde_json::from_str(&out).unwrap();
    let findings = printed["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1, "{out}");
    assert_eq!(findings[0]["file"], open);
    assert_eq!(findings[0]["line"], 2);
    assert_eq!(findings[0]["severity"], "error");
    assert!(!dir.path().join(open).exists(), "nothing is written");
    assert!(
        !dir.path()
            .join(".sorcerer/state/spellbook/report.json")
            .exists(),
        "no report is saved"
    );
    let outside = serde_json::json!({ "files": [{ "path": "../x.py", "text": "" }] });
    write_file(dir.path(), "texts.json", &outside.to_string());
    let (code, _, err) = run(dir.path(), &["check", "--texts", "texts.json"]);
    assert_eq!(code, 2);
    assert!(err.contains("../x.py is outside the project"), "{err}");
}

#[test]
fn rules_lists_the_rules_that_look_at_a_file() {
    let dir = bistro_with_a_sqlite_command();
    let (code, out, err) = run(
        dir.path(),
        &[
            "rules",
            "--json",
            "src/bistro/booking/commands/close_table.py",
        ],
    );
    assert_eq!(code, 0, "{out}{err}");
    let printed: serde_json::Value = serde_json::from_str(&out).unwrap();
    let rules = printed["rules"].as_array().unwrap();
    let ports = rules
        .iter()
        .find(|rule| rule["id"] == "commands-use-ports")
        .expect(&out);
    assert_eq!(ports["severity"], "error");
    write_file(dir.path(), "notes/readme.txt", "hello\n");
    let (code, out, err) = run(dir.path(), &["rules", "notes/readme.txt"]);
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(out, "no rules look at notes/readme.txt\n");
}

#[test]
fn check_on_named_files_checks_only_those() {
    let dir = bistro_with_a_sqlite_command();
    write_file(
        dir.path(),
        "src/bistro/booking/commands/open_table.py",
        "import sqlite3\n",
    );
    let (_, out, _) = run(
        dir.path(),
        &["check", "src/bistro/booking/commands/open_table.py"],
    );
    assert!(out.contains("open_table.py:1"), "{out}");
    assert!(!out.contains("close_table"), "{out}");
}

#[test]
fn a_broken_rules_file_stops_check_with_exit_2() {
    let dir = bistro_project();
    write_file(
        dir.path(),
        ".sorcerer/spellbook/rules.toml",
        "[rules.a]\nfiles = \"x\"\n",
    );
    let (code, _, err) = run(dir.path(), &["check"]);
    assert_eq!(code, 2);
    assert!(
        err.contains("rules.toml: rule a: `message` is missing"),
        "{err}"
    );
}

#[test]
fn doctor_names_the_rules_file_and_the_report() {
    let dir = bistro_with_a_sqlite_command();
    let (code, out, err) = run(dir.path(), &["doctor"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(
        out.contains("rules        ok    4 rules: adapters-in-main, commands-use-ports, failures-returned, web-uses-commands\n"),
        "{out}"
    );
    assert!(
        out.contains("report       ok    no report.json yet"),
        "{out}"
    );
    run(dir.path(), &["check"]);
    let (_, out, _) = run(dir.path(), &["doctor"]);
    assert!(
        out.contains("report.json version 1, 1 finding at the last check, 2026-11-22 12:00 UTC"),
        "{out}"
    );
    write_file(
        dir.path(),
        ".sorcerer/spellbook/rules.toml",
        "[rules.a]\nfiles = \"x\"\n",
    );
    let (code, out, _) = run(dir.path(), &["doctor"]);
    assert_eq!(code, 2);
    assert!(
        out.contains("rules        FAIL  .sorcerer/spellbook/rules.toml: rule a:"),
        "{out}"
    );
}

const CLOSE_TABLE: &str = "src/bistro/booking/commands/close_table.py";

/// Bistro with its rules and generators, a `close_table` command made by `new`, and
/// `import sqlite3` added by hand on line 4.
fn bistro_with_sqlite_in_close_table() -> tempfile::TempDir {
    let dir = bistro_project();
    use_corpus_rules(dir.path(), "bistro");
    let (code, _, err) = run(
        dir.path(),
        &["new", "command", "--set", "command=close_table"],
    );
    assert_eq!(code, 0, "{err}");
    let path = dir.path().join(CLOSE_TABLE);
    let text = std::fs::read_to_string(&path).unwrap();
    let mut lines: Vec<&str> = text.lines().collect();
    lines.insert(3, "import sqlite3");
    std::fs::write(&path, format!("{}\n", lines.join("\n"))).unwrap();
    dir
}

#[test]
fn the_fix_session_of_the_design_runs_end_to_end() {
    let dir = bistro_with_sqlite_in_close_table();
    let at = format!("{CLOSE_TABLE}:4");

    let (code, out, _) = run(dir.path(), &["check"]);
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains(&format!(
            "✗ {CLOSE_TABLE}:4  commands-use-ports — Commands and queries talk to ports, not the database (python-htmx: ports & adapters)  (fixes: Use a port the service has · Add a port and use it)\n"
        )),
        "{out}"
    );
    let (code, json, _) = run(dir.path(), &["check", "--json"]);
    assert_eq!(code, 1);
    assert!(
        json.contains("\"missing\": [\n            \"port\"\n          ]"),
        "{json}"
    );

    let (code, _, err) = run(dir.path(), &["fix", &at]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("table_repository"), "{err}");
    assert!(err.contains("give it with --set port=VALUE"), "{err}");

    let (code, out, err) = run(
        dir.path(),
        &["fix", &at, "--set", "port=table_repository", "--plan"],
    );
    assert_eq!(code, 0, "{err}");
    assert!(
        out.starts_with("Use a port the service has: use-port (2 files changed, 0 new, 0 holes)\n"),
        "{out}"
    );
    assert!(out.contains(&format!("  ~ {CLOSE_TABLE}  ")), "{out}");
    assert!(out.contains(&format!("--- {CLOSE_TABLE}\n@@ ")), "{out}");
    assert!(out.contains("-import sqlite3\n"), "{out}");
    assert!(
        out.contains("+    return CloseTable(table_repository=InMemoryTableRepository())\n"),
        "{out}"
    );
    assert!(out.ends_with("nothing written (--plan)\n"), "{out}");
    assert!(
        std::fs::read_to_string(dir.path().join(CLOSE_TABLE))
            .unwrap()
            .contains("import sqlite3")
    );

    let (code, out, err) = run(dir.path(), &["fix", &at, "--set", "port=table_repository"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.ends_with("applied: 2 files changed, 0 written\n"),
        "{out}"
    );
    let (_, out, _) = run(dir.path(), &["check", CLOSE_TABLE]);
    assert!(!out.contains("commands-use-ports"), "{out}");

    let (code, out, err) = run(dir.path(), &["fix", &at, "--set", "port=table_repository"]);
    assert_eq!(code, 3, "{out}{err}");
    assert_eq!(out, "nothing to do: the fix is already applied\n");
}

/// The starter corpus's project: empty but for `.sorcerer/spellbook/` (generators `app`,
/// `migration`, `page`).
fn starter_project() -> tempfile::TempDir {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/spellbook/starter");
    let corpus: CorpusFile = read_toml(&dir.join("corpus.toml"));
    project_of(&dir, &corpus, Base::Overlaid)
}

const FONT: &str = "static/fonts/mark.woff2";

#[test]
fn new_in_an_empty_project_copies_the_font_and_prints_the_chains_notes_once() {
    let dir = starter_project();
    let (code, out, err) = run(dir.path(), &["new", "app", "--set", "app=tracker"]);
    assert_eq!(code, 0, "{err}");
    let font = std::fs::read(dir.path().join(FONT)).unwrap();
    let source = std::fs::read(
        dir.path()
            .join(".sorcerer/spellbook/generators/app/files/fonts/mark.woff2"),
    )
    .unwrap();
    assert_eq!(font, source);
    let font_row = out.lines().find(|line| line.contains(FONT)).unwrap();
    assert!(
        font_row.ends_with(&format!("(binary, {} bytes)", font.len())),
        "{out}"
    );
    // the plan's clock names the migration the app's [[uses]] plans
    assert!(
        dir.path()
            .join("migrations/20261122120000_init.sql")
            .is_file()
    );
    // app's notes, then migration's, each line once
    assert!(
        out.ends_with("cd tracker && cp .env.example .env\ncargo run\n"),
        "{out}"
    );
}

#[test]
fn a_timestamp_given_names_the_whole_chains_files_and_json_carries_the_notes() {
    let dir = starter_project();
    let (code, out, err) = run(
        dir.path(),
        &[
            "new",
            "app",
            "--set",
            "app=tracker",
            "--set",
            "timestamp=20260101093000",
            "--plan",
            "--json",
        ],
    );
    assert_eq!(code, 0, "{err}");
    let report: serde_json::Value = serde_json::from_str(&out).unwrap();
    let paths: Vec<&str> = report["plan"]["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["path"].as_str().unwrap())
        .collect();
    assert!(
        paths.contains(&"migrations/20260101093000_init.sql"),
        "{paths:?}"
    );
    let font = &report["plan"]["files"][3];
    assert_eq!(font["path"], FONT);
    assert!(font["binary"].as_u64().unwrap() > 0, "{font}");
    assert_eq!(
        report["plan"]["notes"],
        serde_json::json!(["cd tracker && cp .env.example .env", "cargo run"])
    );
}

#[test]
fn a_plan_shows_a_binary_file_by_its_size() {
    let dir = starter_project();
    let (code, out, err) = run(dir.path(), &["new", "app", "--set", "app=x", "--plan"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains(&format!("--- {FONT}\n(binary, ")), "{out}");
    assert!(!dir.path().join(FONT).exists());
}

/// Runs git in a folder, with no signing and a fixed author; what it printed.
fn git(dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .args([
            "-c",
            "user.email=pack@example.com",
            "-c",
            "user.name=pack",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

/// A local pack repository: `pack.toml` (when named), a config, a rules file and a state folder,
/// tagged `v1`, then a second commit on top. Returns the folder and v1's commit.
fn pack_repository(name: Option<&str>) -> (tempfile::TempDir, String) {
    let pack = tempfile::tempdir().unwrap();
    let root = pack.path();
    git(root, &["init", "-q"]);
    if let Some(name) = name {
        write_file(root, "pack.toml", &format!("name = \"{name}\"\n"));
    }
    write_file(
        root,
        ".sorcerer/config.toml",
        "[spellbook]\nenabled = true\n",
    );
    write_file(root, ".sorcerer/spellbook/rules.toml", "# v1\n");
    write_file(root, ".sorcerer/state/remembered.json", "{}\n");
    git(root, &["add", "-A", "-f"]);
    git(root, &["commit", "-q", "-m", "v1"]);
    git(root, &["tag", "v1"]);
    let v1 = git(root, &["rev-parse", "HEAD"]);
    write_file(root, ".sorcerer/spellbook/rules.toml", "# v2\n");
    git(root, &["commit", "-q", "-a", "-m", "v2"]);
    (pack, v1)
}

#[test]
fn init_pack_copies_the_packs_sorcerer_keeps_the_projects_own_and_records_the_commit() {
    let (pack, v1) = pack_repository(Some("rust-web"));
    let project = tempfile::tempdir().unwrap();
    write_file(project.path(), ".sorcerer/config.toml", "# mine\n");
    let address = format!("{}@v1", pack.path().display());
    let (code, out, err) = run(project.path(), &["init", "--pack", &address]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.starts_with(&format!("pack rust-web at {}: 1 file copied", &v1[..12])),
        "{out}"
    );
    assert!(
        out.contains("= .sorcerer/config.toml  (the project's own, kept)"),
        "{out}"
    );
    let sorcerer = project.path().join(".sorcerer");
    assert_eq!(
        std::fs::read_to_string(sorcerer.join("config.toml")).unwrap(),
        "# mine\n"
    );
    assert_eq!(
        std::fs::read_to_string(sorcerer.join("spellbook/rules.toml")).unwrap(),
        "# v1\n"
    );
    assert!(!sorcerer.join("state/remembered.json").exists());
    let record: toml::Table = std::fs::read_to_string(sorcerer.join("pack.toml"))
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(record["name"].as_str(), Some("rust-web"));
    assert_eq!(record["repo"].as_str(), Some(pack.path().to_str().unwrap()));
    assert_eq!(record["rev"].as_str(), Some(v1.as_str()));
}

#[test]
fn init_pack_without_a_revision_takes_the_default_branch_and_names_the_pack_by_its_folder() {
    let (pack, v1) = pack_repository(None);
    let project = tempfile::tempdir().unwrap();
    let address = pack.path().display().to_string();
    let (code, _, err) = run(project.path(), &["init", "--pack", &address]);
    assert_eq!(code, 0, "{err}");
    let sorcerer = project.path().join(".sorcerer");
    assert_eq!(
        std::fs::read_to_string(sorcerer.join("spellbook/rules.toml")).unwrap(),
        "# v2\n"
    );
    let record: toml::Table = std::fs::read_to_string(sorcerer.join("pack.toml"))
        .unwrap()
        .parse()
        .unwrap();
    let folder = pack.path().file_name().unwrap().to_str().unwrap();
    assert_eq!(record["name"].as_str(), Some(folder));
    assert_ne!(record["rev"].as_str(), Some(v1.as_str()));
}

#[test]
fn init_pack_refuses_a_project_with_a_spellbook_and_a_revision_git_lacks() {
    let (pack, _) = pack_repository(Some("rust-web"));
    let project = tempfile::tempdir().unwrap();
    write_file(project.path(), ".sorcerer/spellbook/rules.toml", "# mine\n");
    let address = pack.path().display().to_string();
    let (code, _, err) = run(project.path(), &["init", "--pack", &address]);
    assert_eq!(code, 2);
    assert_eq!(
        err,
        "spellbook: the project has .sorcerer/spellbook/ already; a pack is copied only into a project without one, and `spellbook init --update` updates the pack it took (nothing was written)\n"
    );
    assert!(!project.path().join(".sorcerer/pack.toml").exists());

    let empty = tempfile::tempdir().unwrap();
    let address = format!("{}@no-such-tag", pack.path().display());
    let (code, _, err) = run(empty.path(), &["init", "--pack", &address]);
    assert_eq!(code, 2);
    assert!(
        err.starts_with("spellbook: the pack could not be fetched: git checkout: "),
        "{err}"
    );
    assert!(!empty.path().join(".sorcerer").exists());
}

/// bistro with `usecase`, whose `port` is a file in `adapters/` that no service has yet, and
/// three generators that write into `adapters/`: only `adapter` makes a file `port` can choose.
fn project_with_no_adapters_yet() -> tempfile::TempDir {
    let dir = bistro_project();
    let root = dir.path();
    write_generator(
        root,
        "usecase",
        "name = \"Usecase\"\nlanguage = \"python\"\n\
         [inputs.service]\ntype = \"ident\"\nprompt = \"The name\"\n\
         [inputs.port]\ntype = \"enum\"\none_of = \"ports\"\nprompt = \"The port\"\n\
         [query.ports]\nglob = \"src/bistro/{= service =}/adapters/*.py\"\n\
         exclude = [\"src/bistro/{= service =}/adapters/__init__.py\"]\nvalue = \"stem\"\n\
         [[edits]]\ncreate = \"src/bistro/{= service =}/uses_{= port =}.py\"\ntext = \"\"\n",
        &[],
    );
    write_generator(
        root,
        "package",
        "name = \"Package\"\nlanguage = \"python\"\n[inputs.service]\ntype = \"ident\"\nprompt = \"The name\"\n\
         [derive]\ndir = \"src/bistro/{= service|snake =}/adapters\"\n\
         [[edits]]\ncreate = \"{= dir =}/__init__.py\"\ntext = \"\"\n",
        &[],
    );
    write_generator(
        root,
        "adapter",
        "name = \"Adapter\"\nlanguage = \"python\"\n\
         [inputs.service]\ntype = \"ident\"\nprompt = \"The name\"\n[inputs.adapter]\ntype = \"ident\"\nprompt = \"The name\"\n\
         [derive]\ndir = \"src/bistro/{= service|snake =}/adapters\"\n\
         [[edits]]\ncreate = \"{= dir =}/{= adapter|snake =}.py\"\ntext = \"\"\n",
        &[],
    );
    write_generator(
        root,
        "page",
        "name = \"Page\"\nlanguage = \"python\"\n[inputs.page]\ntype = \"ident\"\nprompt = \"The name\"\n\
         [[edits]]\ncreate = \"src/bistro/booking/adapters/{= page =}.html\"\ntext = \"\"\n",
        &[],
    );
    dir
}

#[test]
fn make_one_first_names_only_a_generator_that_writes_a_file_the_enum_can_choose() {
    let dir = project_with_no_adapters_yet();
    let (code, _, err) = run(dir.path(), &["new", "usecase", "--set", "service=booking"]);
    assert_eq!(code, 2, "{err}");
    assert_eq!(
        err,
        "spellbook: port: nothing matches src/bistro/booking/adapters/*.py\n  \
         make one first: spellbook new adapter --set service=booking\n"
    );
}

#[test]
fn model_lists_aggregates_and_files_that_are_not() {
    let dir = model_project();
    write_file(
        dir.path(),
        "src/features/workouts/domain/plan.rs",
        "pub struct A { id: AId }\npub struct B { id: BId }\n",
    );
    let (code, out, _) = run(dir.path(), &["model"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("exercises · Exercise   src/features/exercises/domain/exercise.rs"),
        "{out}"
    );
    assert!(
        out.contains("workouts · Workout     src/features/workouts/domain/workout.rs"),
        "{out}"
    );
    let (_, not) = out
        .split_once("not aggregates:")
        .expect("a not-aggregates list");
    assert!(
        not.contains("src/features/workouts/domain/plan.rs") && not.contains("holds two roots"),
        "{out}"
    );
    assert!(!not.contains("workout.rs"), "{out}");
}

#[test]
fn model_by_name_prints_the_screen() {
    let dir = model_project();
    let (code, out, _) = run(dir.path(), &["model", "Workout"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("Root        Workout"), "{out}");
    assert!(out.contains("  owner     owner → User"), "{out}");
    assert!(out.contains("log_set(entry, reps, weight)"), "{out}");
    assert!(!out.contains("problems:"), "{out}");
}

#[test]
fn model_by_name_with_its_feature() {
    let dir = model_project();
    let (code, out, _) = run(dir.path(), &["model", "workouts::Workout"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("Root        Workout"), "{out}");
}

#[test]
fn model_by_unknown_name_stops_with_1() {
    let dir = model_project();
    let (code, _, err) = run(dir.path(), &["model", "Nope"]);
    assert_eq!(code, 1);
    assert!(
        err.contains("no aggregate is named \"Nope\" (spellbook model lists them)"),
        "{err}"
    );
}

#[test]
fn model_by_ambiguous_name_lists_spellings() {
    let dir = model_project();
    write_file(
        dir.path(),
        "src/features/catalog/domain/exercise.rs",
        "pub struct Exercise { id: ExerciseId, name: String }\n",
    );
    let (code, _, err) = run(dir.path(), &["model", "Exercise"]);
    assert_eq!(code, 1);
    assert!(
        err.contains("\"Exercise\" is a root in catalog and exercises: write catalog::Exercise or exercises::Exercise."),
        "{err}"
    );
    let (code, out, _) = run(dir.path(), &["model", "catalog::Exercise"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("src/features/catalog/domain/exercise.rs"),
        "{out}"
    );
}

#[test]
fn model_by_path_reads_the_file() {
    let dir = model_project();
    let (code, out, _) = run(
        dir.path(),
        &["model", "./src/features/exercises/domain/exercise.rs"],
    );
    assert_eq!(code, 0);
    assert!(out.starts_with("Root        Exercise"), "{out}");
}

#[test]
fn model_by_path_explains_two_roots() {
    let dir = model_project();
    write_file(
        dir.path(),
        "src/features/workouts/domain/plan.rs",
        "pub struct A { id: AId }\npub struct B { id: BId }\n",
    );
    let (code, out, err) = run(
        dir.path(),
        &["model", "src/features/workouts/domain/plan.rs"],
    );
    assert_eq!(code, 1);
    assert!(out.is_empty(), "{out}");
    assert!(
        err.contains("src/features/workouts/domain/plan.rs: holds two roots, A and B"),
        "{err}"
    );
}

#[test]
fn model_by_path_outside_the_roots_says_so() {
    let dir = model_project();
    let (code, _, err) = run(
        dir.path(),
        &["model", "src/features/accounts/domain/user.rs"],
    );
    assert_eq!(code, 1);
    assert!(
        err.contains("user.rs: model.toml excludes it (\"src/features/accounts/**\")"),
        "{err}"
    );
}

#[test]
fn model_without_model_toml_says_so() {
    let dir = model_project();
    std::fs::remove_file(dir.path().join(".sorcerer/spellbook/model.toml")).unwrap();
    for rest in [&["model"][..], &["model", "Workout"][..]] {
        let (code, _, err) = run(dir.path(), rest);
        assert_eq!(code, 2);
        assert!(
            err.contains("this project has no .sorcerer/spellbook/model.toml: the pack declares where aggregates live"),
            "{err}"
        );
    }
}

#[test]
fn model_json_is_the_datum() {
    let dir = model_project();
    let (code, out, _) = run(dir.path(), &["model", "Workout", "--json"]);
    assert_eq!(code, 0);
    let datum: serde_json::Value = serde_json::from_str(&out).expect("JSON");
    let conventions = spellbook::adapters::generator_dir::project_model_conventions(dir.path())
        .unwrap()
        .unwrap();
    let tables = spellbook::adapters::generator_dir::project_tables(dir.path()).unwrap();
    let wired = wired_at(dir.path());
    let found = spellbook::usecases::find_aggregates::find_aggregates(
        &wired.view,
        &wired.shapes,
        &conventions,
        &tables,
    )
    .unwrap();
    assert_eq!(datum, found.named("Workout").unwrap().json());
}

#[test]
fn model_prints_the_problems_under_the_screen() {
    let dir = model_project();
    write_file(
        dir.path(),
        "src/features/workouts/domain/workout.rs",
        &WORKOUT_RS.replace(
            "    notes: Option<String>,\n",
            "    notes: Option<String>,\n    later: Option<Vec<Entry>>,\n",
        ),
    );
    let (code, out, _) = run(dir.path(), &["model", "Workout"]);
    assert_eq!(code, 0);
    assert!(
        out.contains(
            "problems:\n  Workout.later: write Vec<Entry>: an empty list already says there are none\n"
        ),
        "{out}"
    );
}

#[test]
fn model_from_a_subfolder_reads_a_path_from_there() {
    let dir = model_project();
    let (code, out, err) = run(
        &dir.path().join("src/features/workouts"),
        &["model", "domain/workout.rs"],
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.starts_with("Root        Workout"), "{out}");
}

#[test]
fn model_json_lists_the_aggregates() {
    let dir = model_project();
    let (code, out, _) = run(dir.path(), &["model", "--json"]);
    assert_eq!(code, 0);
    let all: serde_json::Value = serde_json::from_str(&out).expect("JSON");
    let names: Vec<&str> = all["aggregates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Exercise", "Workout"]);
}

#[test]
fn model_by_the_name_of_a_root_in_a_file_not_read_says_why() {
    let dir = model_project();
    write_file(
        dir.path(),
        "src/features/plans/domain/plan.rs",
        "pub struct Plan { id: PlanId }\n\npub struct Routine { id: RoutineId }\n",
    );
    let (code, _, err) = run(dir.path(), &["model", "Plan"]);
    assert_eq!(code, 1);
    assert_eq!(
        err,
        "src/features/plans/domain/plan.rs: holds two roots, Plan and Routine: keep one \
         aggregate per file\n"
    );
}

#[test]
fn holes_list_shows_the_guide() {
    let dir = bistro_project();
    command_with_guide(dir.path(), true);
    run(
        dir.path(),
        &["new", "command", "--set", "command=cancel_table"],
    );
    let (code, out, _) = run(dir.path(), &["holes"]);
    assert_eq!(code, 0);
    let at = out.find("handle ").expect(&out);
    let after: Vec<&str> = out[at..].lines().take(2).collect();
    assert_eq!(
        after[1].trim(),
        "guide: .sorcerer/spellbook/generators/command/guidance/handling.md",
        "{out}"
    );
    let (_, out, _) = run(dir.path(), &["holes", "--json"]);
    assert!(
        out.contains("\"guide\": \".sorcerer/spellbook/generators/command/guidance/handling.md\""),
        "{out}"
    );
}

#[test]
fn cli_tables_prints_the_screen() {
    let dir = model_project_with_stow();
    let (code, out, err) = run(dir.path(), &["tables", "Workout"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        out,
        "workouts   id ref, owner_id user → users, performed_on date, notes text optional
entries    id ref (surrogate), workout_id ref → workouts, position int, exercise_id ref → exercises
sets       id ref (surrogate), entry_id ref → entries, position int, reps int,
           weight_value float, weight_unit text
           weight: inline columns · default · not reviewed · alternative: own table

record: .sorcerer/spellbook/records/workouts.workout.toml · none yet
"
    );
    let (code, out, _) = run(
        dir.path(),
        &[
            "tables",
            "Workout",
            "--set",
            "tables=Workout.entries.sets.weight=table",
        ],
    );
    assert_eq!(code, 0);
    assert!(out.contains("\nweights    "), "{out}");
    let (code, out, _) = run(
        dir.path(),
        &[
            "tables",
            "Workout",
            "--set",
            "tables=Workout.entries.sets.weight=table,Workout.entries.sets.weight#table=set_weights",
        ],
    );
    assert_eq!(code, 0);
    assert!(out.contains("\nset_weights   "), "{out}");
    assert!(out.contains("table name: renamed"), "{out}");

    std::fs::remove_file(dir.path().join(EXERCISE_REPO_PATH)).unwrap();
    let (code, _, err) = run(dir.path(), &["tables", "Workout"]);
    assert_eq!(code, 1);
    assert_eq!(
        err,
        "Workout.entries.exercise refers to Exercise, which has no repository yet: run stow for \
         Exercise first\n"
    );

    let bare = model_project();
    let (code, _, err) = run(bare.path(), &["tables", "Workout"]);
    assert_eq!(code, 2);
    assert!(err.contains("no generator lays out tables"), "{err}");

    // a generator that does not load is named with its problem
    write_generator(
        bare.path(),
        "stow",
        "name = \"Stow\"\nlanguage = \"rust\"\ncolour = 1\n",
        &[],
    );
    let (code, _, err) = run(bare.path(), &["tables", "Workout"]);
    assert_eq!(code, 2);
    assert!(
        err.contains("\n  generator stow (generator.toml): "),
        "{err}"
    );
}

#[test]
fn cli_tables_names_a_record_change_it_dropped() {
    let dir = model_project_with_stow();
    write_file(
        dir.path(),
        ".sorcerer/spellbook/records/workouts.workout.toml",
        &format!(
            "root = \"Workout\"\nfeature = \"workouts\"\n[shape]\nlines = {}\n[tables]\nchanges = [\"Workout.entries.sets.weight=table\", \"Workout.entries.sets.weight#table=set_weights\"]\n",
            shape_lines_of_workout(dir.path())
        ),
    );
    let (code, out, err) = run(
        dir.path(),
        &[
            "tables",
            "Workout",
            "--set",
            "tables=Workout.entries.sets.weight=inline",
        ],
    );
    assert_eq!(code, 0, "{err}");
    assert!(
        out.ends_with(
            "record: .sorcerer/spellbook/records/workouts.workout.toml · current · from the \
             record, dropped: Workout.entries.sets.weight#table=set_weights\n"
        ),
        "{out}"
    );
}

/// The model's shape lines as a record writes them, read from a plan of `stow`.
fn shape_lines_of_workout(root: &Path) -> String {
    let (_, out, err) = run(root, &["new", "stow", "--set", "root=Workout", "--plan"]);
    let start = out
        .find("lines = [")
        .unwrap_or_else(|| panic!("{out}{err}"));
    let end = start + out[start..].find(']').unwrap();
    out[start + "lines = ".len()..=end].to_string()
}

#[test]
fn a_record_without_tables_leaves_the_reference_to_the_convention() {
    let dir = model_project_with_stow();
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", PEEK_TXT)]);
    let (code, _, err) = run(dir.path(), &["new", "peek", "--set", "root=Exercise"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        dir.path()
            .join(".sorcerer/spellbook/records/exercises.exercise.toml")
            .exists()
    );
    let (code, out, err) = run(dir.path(), &["tables", "Workout", "--json"]);
    assert_eq!(code, 0, "{err}");
    let datum: serde_json::Value = serde_json::from_str(&out).unwrap();
    let entries = datum["tables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|table| table["name"] == "entries")
        .unwrap();
    let exercise = entries["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|column| column["name"] == "exercise_id")
        .unwrap();
    assert_eq!(exercise["target"], "exercises", "{exercise}");
}

#[test]
fn a_column_pointing_at_a_table_names_the_key_it_points_at() {
    let dir = model_project_with_stow();
    let (code, _, err) = run(
        dir.path(),
        &[
            "new",
            "stow",
            "--set",
            "root=Exercise",
            "--set",
            "tables=Exercise#id=exercise_key",
        ],
    );
    assert_eq!(code, 0, "{err}");
    let (code, out, err) = run(
        dir.path(),
        &[
            "tables",
            "Workout",
            "--json",
            "--set",
            "tables=Workout.entries#id=entry_key",
        ],
    );
    assert_eq!(code, 0, "{err}");
    let datum: serde_json::Value = serde_json::from_str(&out).unwrap();
    let table = |name: &str| {
        datum["tables"]
            .as_array()
            .unwrap()
            .iter()
            .find(|table| table["name"] == name)
            .unwrap()
            .clone()
    };
    let column = |table: &serde_json::Value, name: &str| {
        table["columns"]
            .as_array()
            .unwrap()
            .iter()
            .find(|column| column["name"] == name)
            .unwrap()
            .clone()
    };
    let entries = table("entries");
    assert_eq!(
        column(&entries, "exercise_id")["target_column"],
        "exercise_key"
    );
    assert_eq!(column(&entries, "workout_id")["target_column"], "id");
    assert_eq!(
        column(&table("sets"), "entry_id")["target_column"],
        "entry_key"
    );
    assert_eq!(
        column(&table("workouts"), "owner_id")["target_column"],
        "id"
    );
    assert_eq!(column(&entries, "position")["target_column"], "");
}

#[test]
fn a_stop_no_value_can_fix_offers_no_value() {
    let dir = model_project_with_stow();
    std::fs::remove_file(dir.path().join(EXERCISE_REPO_PATH)).unwrap();
    let (code, _, err) = run(dir.path(), &["new", "stow", "--set", "root=Workout"]);
    assert_ne!(code, 0);
    assert!(err.contains("run stow for Exercise first"), "{err}");
    assert!(!err.contains("give it with"), "{err}");

    // a change that names no row is the person's to fix
    let dir = model_project_with_stow();
    let (_, _, err) = run(
        dir.path(),
        &[
            "new",
            "stow",
            "--set",
            "root=Workout",
            "--set",
            "tables=Workout.nope=x",
        ],
    );
    assert!(err.contains("give it with --set tables=VALUE"), "{err}");
}

#[test]
fn cli_tables_json_is_the_datum() {
    let dir = model_project_with_stow();
    let (code, out, _) = run(dir.path(), &["tables", "Workout", "--json"]);
    assert_eq!(code, 0);
    let datum: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(datum["root_table"], "workouts");
    assert_eq!(datum["shared"], false);
    assert_eq!(datum["tables"][2]["name"], "sets");
    assert_eq!(datum["tables"][2]["path"][1]["name"], "entries");
}

// ---- Sequences: `spellbook steps` ----

fn passing_check() -> Vec<String> {
    sorcerer_core::adapters::platform::process::shell_words("echo fine", "echo fine")
}

fn failing_check() -> Vec<String> {
    sorcerer_core::adapters::platform::process::shell_words(
        "echo boom; exit 1",
        "echo boom; exit 1",
    )
}

#[test]
fn cli_steps_lists_sequences() {
    let dir = model_project_with_stash();
    let (code, out, err) = run(dir.path(), &["steps"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "stash   Stash   Peek at a root, then stow it\n");

    write_file(
        dir.path(),
        ".sorcerer/spellbook/sequences/broken.toml",
        "name = 1\n",
    );
    let (code, out, _) = run(dir.path(), &["steps"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("broken   (does not load: .sorcerer/spellbook/sequences/broken.toml: "),
        "{out}"
    );
}

#[test]
fn cli_steps_prints_the_checklist() {
    let dir = model_project_with_stash();
    write_file(dir.path(), PEEK_FILE, "workout\n");
    let (code, out, err) = run(dir.path(), &["steps", "stash", "--set", "root=Workout"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        out,
        "Stash   workouts · Workout\n\n  ✔ 1  Peek  workout.txt\n  ○ 2  Stow  not started\n"
    );

    let (code, _, err) = run(dir.path(), &["steps", "stew", "--set", "root=Workout"]);
    assert_eq!(code, 2);
    assert!(
        err.contains("no sequence `stew` (spellbook steps lists them)"),
        "{err}"
    );
    let (code, _, err) = run(dir.path(), &["steps", "stash", "--set", "root=Nope"]);
    assert_eq!(code, 2);
    assert!(err.contains("no aggregate is named \"Nope\""), "{err}");
}

#[test]
fn cli_steps_without_a_root_shows_the_first_and_lists_the_roots() {
    let dir = model_project_with_stash();
    let (code, out, err) = run(dir.path(), &["steps", "stash"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        out,
        "Stash   exercises · Exercise\n\n  ○ 1  Peek  not started\n  ○ 2  Stow  waits for step 1\n\n\
         roots (pick one with --set root=NAME):\n  exercises · Exercise\n  workouts · Workout\n"
    );
    let (code, out, _) = run(dir.path(), &["steps", "stash", "--json"]);
    assert_eq!(code, 0);
    let reply: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(reply["root"], "Exercise");
}

#[test]
fn cli_steps_check_runs_and_records() {
    let dir = stash_checked_by(&failing_check(), 30);
    let (code, out, err) = run(
        dir.path(),
        &["steps", "stash", "--set", "root=Workout", "--check"],
    );
    assert_eq!(code, 1, "{out}{err}");
    assert!(
        out.contains("  ◐ 2  Stow  workout.txt\n         check failed "),
        "{out}"
    );
    assert!(
        out.contains("step 2 (Stow) failed; its last lines:"),
        "{out}"
    );
    assert!(out.contains("\n  boom\n"), "{out}");
    assert!(dir.path().join(WORKOUT_RECORD).exists());

    let dir = stash_checked_by(&passing_check(), 30);
    let (code, out, err) = run(
        dir.path(),
        &["steps", "stash", "--set", "root=Workout", "--check"],
    );
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("  ✔ 2  Stow  workout.txt\n"), "{out}");
    let (code, out, _) = run(dir.path(), &["steps", "stash", "--set", "root=Workout"]);
    assert_eq!(code, 0);
    assert!(out.contains("  ✔ 2  Stow"), "{out}");
}

#[test]
fn cli_steps_json_is_the_reply() {
    let dir = stash_checked_by(&passing_check(), 30);
    let (code, out, err) = run(
        dir.path(),
        &["steps", "stash", "--set", "root=Workout", "--json"],
    );
    assert_eq!(code, 0, "{err}");
    let reply: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(reply["sequence"], "stash");
    assert_eq!(reply["name"], "Stash");
    assert_eq!(reply["input"], "root");
    assert_eq!(reply["root"], "Workout");
    assert_eq!(reply["trusted"], true);
    assert_eq!(
        reply["roots"][1],
        serde_json::json!({"name": "Workout", "feature": "workouts"})
    );
    let step = &reply["steps"][1];
    assert_eq!(step["number"], 2);
    assert_eq!(step["generator"], "stow");
    assert_eq!(step["status"], "partial");
    assert_eq!(step["mark"], "◐");
    assert_eq!(step["line"], "workout.txt");
    assert_eq!(step["notes"], serde_json::json!(["check not run"]));
    assert_eq!(step["check"]["state"], "not run");
    assert!(
        step["check"]["command"]
            .as_str()
            .unwrap()
            .contains("echo fine")
    );
    assert_eq!(reply["output_tail"], serde_json::Value::Null);
    assert_eq!(reply["problem"], serde_json::Value::Null);
}

#[test]
fn spellbook_status_prints_the_buffer_lines() {
    let dir = model_project_with_stash();
    write_file(dir.path(), PEEK_FILE, "workout\n");
    let (code, out, err) = run(dir.path(), &["status", "Workout"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(
        out,
        "workouts · Workout   1 of 2 steps done\n\n  ✔ 1  Peek  workout.txt\n  ○ 2  Stow  not started\n\n\
         ○ exercises · Exercise  0 of 2 · step 1: not started\n"
    );
    let (code, _, err) = run(dir.path(), &["status", "Nope"]);
    assert_eq!(code, 2);
    assert!(err.contains("no aggregate is named \"Nope\""), "{err}");
}

#[test]
fn spellbook_status_json_is_the_payload() {
    let dir = model_project_with_stash();
    let (code, out, err) = run(dir.path(), &["status", "--json"]);
    assert_eq!(code, 0, "{err}");
    let reply: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(reply["root"], "Exercise");
    assert_eq!(reply["trusted"], true);
    assert_eq!(reply["flows"][0]["steps"][0]["key"], "peek");
    assert_eq!(reply["roots"].as_array().unwrap().len(), 2);
}

#[test]
fn spellbook_status_with_a_problem_prints_it_and_exits_1() {
    let dir = model_project_with_stash();
    write_file(
        dir.path(),
        ".sorcerer/spellbook/records/workouts.workout.toml",
        "root = 1\n",
    );
    let (code, out, err) = run(dir.path(), &["status", "Workout"]);
    assert_eq!(code, 1, "{err}");
    assert!(
        out.lines()
            .nth(1)
            .is_some_and(|line| line.starts_with("problem: ")),
        "{out}"
    );
}

#[test]
fn new_says_what_it_began() {
    let dir = model_project_with_begin();
    let (code, out, err) = run(dir.path(), &["new", "begin", "--set", "name=Routine"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("This starts Stash: 2 steps."), "{out}");
    assert!(
        out.contains("Routine starts Stash (2 steps). Next: Peek.\n"),
        "{out}"
    );
    let (_, out, _) = run(dir.path(), &["list"]);
    assert!(out.contains("begin · starts Stash (2 steps)"), "{out}");
    assert!(out.contains("peek · Stash step 1"), "{out}");
}

#[test]
fn a_start_whose_file_reads_as_no_root_says_nothing_after() {
    let dir = model_project_with_begin();
    write_generator(
        dir.path(),
        "begin",
        BEGIN_TOML,
        &[("begin.rs.dt", "pub fn {= name|snake =}() {}\n")],
    );
    let (code, out, err) = run(dir.path(), &["new", "begin", "--set", "name=Routine"]);
    assert_eq!(code, 0, "{err}");
    assert!(!out.contains("starts Stash ("), "{out}");
}
