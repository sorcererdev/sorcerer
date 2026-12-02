//! The rules files of the corpora: their path patterns on the bases' real paths, and the loader.

mod support;

use sorcerer_core::domain::project::Project;
use spellbook::adapters::rules_toml::load_rules;
use spellbook::domain::rule::{RuleBody, parse_rules};
use spellbook::domain::rule_query::query_text;
use support::*;

fn corpus_rules(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpus/spellbook")
        .join(name)
        .join("spellbook/rules.toml");
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn path_patterns_over_every_files_line_in_both_corpora() {
    let python = parse_rules(&corpus_rules("bistro")).unwrap();
    let by_id = |id: &str| python.iter().find(|rule| rule.id == id).unwrap();
    let commands = by_id("commands-use-ports");
    let applies = |rule: &spellbook::domain::rule::Rule, path: &str| rule.applies_to(path);
    assert!(applies(
        commands,
        "src/bistro/booking/commands/create_booking.py"
    ));
    assert!(applies(
        commands,
        "src/bistro/booking/queries/get_day_schedule.py"
    ));
    assert!(!applies(
        commands,
        "src/bistro/booking/commands/__init__.py"
    ));
    assert!(!applies(
        commands,
        "src/bistro/booking/commands/create_booking__test.py"
    ));
    assert!(!applies(
        commands,
        "src/bistro/booking/ports/id_generator/id_generator.py"
    ));
    let slots = commands
        .files
        .matches("src/bistro/booking/commands/create_booking.py")
        .unwrap();
    assert_eq!(slots["kind"], "commands");
    assert_eq!(slots["service"], "booking");
    let web = by_id("web-uses-commands");
    assert!(applies(web, "src/bistro/web/bookings/routes.py"));
    assert!(applies(web, "src/bistro/web/app.py"));
    assert!(!applies(web, "src/bistro/web/bookings/routes__test.py"));
    let adapters = by_id("adapters-in-main");
    assert!(applies(
        adapters,
        "src/bistro/booking/commands/create_booking.py"
    ));
    assert!(!applies(adapters, "src/bistro/main.py"));
    assert!(!applies(
        adapters,
        "src/bistro/booking/ports/booking_repository/sqlite_booking_repository.py"
    ));
    assert!(!applies(adapters, "src/bistro/web/app.py"));
    let failures = by_id("failures-returned");
    assert!(applies(
        failures,
        "src/bistro/booking/commands/cancel_booking.py"
    ));
    assert!(!applies(
        failures,
        "src/bistro/booking/queries/get_day_schedule.py"
    ));

    let rust = parse_rules(&corpus_rules("bistro-rs")).unwrap();
    assert_eq!(rust.len(), 2);
    let rust_by_id = |id: &str| rust.iter().find(|rule| rule.id == id).unwrap();
    let panics = rust_by_id("commands-no-panic");
    assert!(applies(panics, "src/booking/commands/create_booking.rs"));
    assert!(!applies(panics, "src/booking/commands/mod.rs"));
    assert!(!applies(panics, "src/booking/queries/get_day_schedule.rs"));
    let ports = rust_by_id("commands-use-ports");
    assert!(applies(ports, "src/booking/commands/create_booking.rs"));
    assert!(applies(ports, "src/booking/queries/get_day_schedule.rs"));
    assert!(!applies(ports, "src/booking/commands/mod.rs"));
    assert!(!applies(ports, "src/web/bookings/routes.rs"));
    assert!(!applies(
        ports,
        "src/booking/ports/booking_repository/file.rs"
    ));
}

#[test]
fn the_corpus_rules_compile_to_queries_the_grammars_accept() {
    for (name, language) in [("bistro", "python"), ("bistro-rs", "rust")] {
        let loaded = loaded(language);
        for rule in parse_rules(&corpus_rules(name)).unwrap() {
            let RuleBody::Match(form) = &rule.body else {
                continue;
            };
            let text = query_text(form);
            sorcerer_core::domain::query::compile(&loaded.grammar, &rule.id, &text)
                .unwrap_or_else(|e| panic!("{}: {e}\n{text}", rule.id));
        }
    }
}

#[test]
fn no_rules_file_means_no_rules_and_a_bad_one_names_itself() {
    let dir = bistro_project();
    let project = Project::open(dir.path()).unwrap();
    assert!(load_rules(&project).unwrap().is_empty());
    write_file(
        dir.path(),
        ".sorcerer/spellbook/rules.toml",
        "[rules.a]\nfiles = \"x\"\n",
    );
    let problem = load_rules(&Project::open(dir.path()).unwrap()).unwrap_err();
    assert_eq!(
        problem.to_string(),
        ".sorcerer/spellbook/rules.toml: rule a: `message` is missing: the sentence a finding says"
    );
}

#[test]
fn a_finding_carries_its_span_and_the_runner_finds_the_node_around_it() {
    use spellbook::adapters::query_rules::QueryRules;
    use spellbook::ports::rule_runner::RuleRunner;
    use std::path::Path;

    let dir = bistro_project();
    use_corpus_rules(dir.path(), "bistro");
    let wired = wired_at(dir.path());
    let rules = load_rules(&wired.project).unwrap();
    let commands: Vec<&spellbook::domain::rule::Rule> = rules
        .iter()
        .filter(|rule| rule.id == "commands-use-ports")
        .collect();
    let runner = QueryRules::new(&wired.grammars);
    let file = Path::new("src/bistro/booking/commands/close_table.py");
    let text = "\"\"\"Close a table.\"\"\"\n\nimport sqlite3\n\n\ndef handle(path):\n    conn = sqlite3.connect(path)\n    return conn\n";
    let found = runner.findings_in(file, text, &commands).unwrap();
    let import = found.iter().find(|f| f.line == 3).unwrap();
    assert_eq!(
        &text[import.span.start_byte..import.span.end_byte],
        "import sqlite3"
    );
    assert_eq!((import.span.start_row, import.span.end_row), (2, 2));
    let kinds = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    let itself = runner
        .enclosing(
            file,
            text,
            import.span,
            &kinds(&["import_statement", "import_from_statement"]),
        )
        .unwrap()
        .unwrap();
    assert_eq!(itself, import.span);

    let call = found.iter().find(|f| f.line == 7).unwrap();
    assert_eq!(call.node_text, "sqlite3.connect");
    let statement = runner
        .enclosing(
            file,
            text,
            call.span,
            &kinds(&["expression_statement", "return_statement"]),
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        &text[statement.start_byte..statement.end_byte],
        "conn = sqlite3.connect(path)"
    );
    assert_eq!(
        runner
            .enclosing(file, text, call.span, &kinds(&["class_definition"]))
            .unwrap(),
        None
    );
}

/// The lines of a file a rule finds something on, the rule read from its `rules.toml` text and
/// run on the vendored grammars.
fn lines_found(rules_toml: &str, file: &str, text: &str) -> Vec<u32> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".sorcerer")).unwrap();
    let wired = wired_at(dir.path());
    lines_found_with(&wired.grammars, rules_toml, file, text)
}

fn lines_found_with(
    grammars: &dyn spellbook::ports::grammars::Grammars,
    rules_toml: &str,
    file: &str,
    text: &str,
) -> Vec<u32> {
    use spellbook::adapters::query_rules::QueryRules;
    use spellbook::ports::rule_runner::RuleRunner;

    let rules = parse_rules(rules_toml).unwrap();
    let rules: Vec<&spellbook::domain::rule::Rule> = rules.iter().collect();
    QueryRules::new(grammars)
        .findings_in(std::path::Path::new(file), text, &rules)
        .unwrap()
        .iter()
        .map(|finding| finding.line)
        .collect()
}

/// A rule finding `.expect(…)` calls in Rust files, skipping items marked `#[cfg(test)]`.
const NO_EXPECT_OUTSIDE_TESTS: &str = r#"
[rules.no-expect]
files            = "**/*.rs"
match            = { kind = "call_expression", regex = "expect" }
message          = "no expect"
except_annotated = '^#\[cfg\(test\)\]$'
"#;

#[test]
fn a_finding_in_a_cfg_test_function_is_skipped() {
    let text = "#[cfg(test)]\nfn sample() { x.expect(\"\") }\n\nfn real() { y.expect(\"\") }\n";
    assert_eq!(lines_found(NO_EXPECT_OUTSIDE_TESTS, "src/a.rs", text), [4]);
}

#[test]
fn a_finding_in_a_cfg_test_module_is_skipped() {
    let text = "fn real() { y.expect(\"\") }\n\n#[cfg(test)]\nmod tests {\n    fn sample() {\n        x.expect(\"\");\n    }\n}\n";
    assert_eq!(lines_found(NO_EXPECT_OUTSIDE_TESTS, "src/a.rs", text), [1]);
}

#[test]
fn stacked_attributes_and_a_comment_between_still_count() {
    let text = "#[cfg(test)]\n#[allow(dead_code)]\n// note\nfn f() { x.expect(\"\") }\n\n#[allow(dead_code)]\n#[cfg(test)]\n/* note */\nfn g() { x.expect(\"\") }\n";
    assert!(lines_found(NO_EXPECT_OUTSIDE_TESTS, "src/a.rs", text).is_empty());
}

#[test]
fn cfg_not_test_is_not_skipped() {
    let text = "#[cfg(not(test))]\nfn f() { x.expect(\"\") }\n";
    assert_eq!(lines_found(NO_EXPECT_OUTSIDE_TESTS, "src/a.rs", text), [2]);
}

#[test]
fn an_annotation_marks_only_the_item_it_sits_on() {
    let text = "#[cfg(test)]\nfn sample() {}\n\nfn real() { y.expect(\"\") }\n";
    assert_eq!(lines_found(NO_EXPECT_OUTSIDE_TESTS, "src/a.rs", text), [4]);
}

#[test]
fn a_python_decorated_function_is_skipped() {
    let rules = r#"
[rules.no-open]
files            = "**/*.py"
match            = { kind = "call", regex = "^open" }
message          = "no open"
except_annotated = '^@pytest\.fixture'
"#;
    let text = "@pytest.fixture(scope=\"module\")\n@other\ndef sample():\n    return open(\"x\")\n\n\n@other\ndef real():\n    return open(\"y\")\n";
    assert_eq!(lines_found(rules, "src/a.py", text), [9]);
}

#[test]
fn without_the_key_nothing_changes() {
    let rules = NO_EXPECT_OUTSIDE_TESTS.replace("except_annotated", "# except_annotated");
    let text = "#[cfg(test)]\nfn sample() { x.expect(\"\") }\n";
    assert_eq!(lines_found(&rules, "src/a.rs", text), [2]);
}

#[test]
fn a_language_without_annotations_scm_finds_as_before() {
    use sorcerer_core::domain::language::Loaded;
    use std::sync::Arc;

    /// Rust with no query files at all, so no `annotations.scm`.
    struct RustWithoutQueries(Arc<Loaded>);
    impl spellbook::ports::grammars::Grammars for RustWithoutQueries {
        fn for_path(&self, _file: &std::path::Path) -> sorcerer_core::Result<Option<Arc<Loaded>>> {
            Ok(Some(self.0.clone()))
        }
    }

    let rust = loaded("rust");
    let bare = RustWithoutQueries(Arc::new(Loaded {
        language: rust.language.clone(),
        grammar: rust.grammar.clone(),
        obtained: rust.obtained.clone(),
        queries: Vec::new(),
    }));
    let text = "#[cfg(test)]\nfn sample() { x.expect(\"\") }\n";
    assert_eq!(
        lines_found_with(&bare, NO_EXPECT_OUTSIDE_TESTS, "src/a.rs", text),
        [2]
    );
}

#[test]
fn except_annotated_must_be_a_regex_that_compiles() {
    let problem = parse_rules(
        "[rules.a]\nfiles = \"x\"\nmessage = \"m\"\nmatch = { kind = \"k\" }\nexcept_annotated = \"(\"\n",
    )
    .unwrap_err();
    assert!(
        problem.starts_with("rule a: except_annotated: the regex `(` does not compile"),
        "{problem}"
    );
}

/// The same rule, written to skip inner attributes too: their text starts `#!`.
const NO_EXPECT_OUTSIDE_TESTS_INNER_TOO: &str = r#"
[rules.no-expect]
files            = "**/*.rs"
match            = { kind = "call_expression", regex = "expect" }
message          = "no expect"
except_annotated = '^#!?\[cfg\(test\)\]$'
"#;

#[test]
fn an_inner_cfg_test_attribute_skips_its_whole_file() {
    let text = "#![cfg(test)]\n\nfn sample() { x.expect(\"\") }\n";
    assert!(lines_found(NO_EXPECT_OUTSIDE_TESTS_INNER_TOO, "src/a.rs", text).is_empty());
}

#[test]
fn an_inner_cfg_test_attribute_skips_only_its_module() {
    let text = "mod tests {\n    #![cfg(test)]\n    fn sample() { x.expect(\"\") }\n}\n\nfn real() { y.expect(\"\") }\n";
    assert_eq!(
        lines_found(NO_EXPECT_OUTSIDE_TESTS_INNER_TOO, "src/a.rs", text),
        [6]
    );
}

#[test]
fn the_regex_reads_the_attribute_as_written() {
    let spaced = "#[cfg( test )]\nfn sample() { x.expect(\"\") }\n";
    assert_eq!(
        lines_found(NO_EXPECT_OUTSIDE_TESTS, "src/a.rs", spaced),
        [2]
    );
    let inner = "#![cfg(test)]\nfn sample() { x.expect(\"\") }\n";
    assert_eq!(lines_found(NO_EXPECT_OUTSIDE_TESTS, "src/a.rs", inner), [2]);
}
