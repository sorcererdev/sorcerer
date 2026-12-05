#![allow(clippy::too_many_lines)]
mod support;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use sorcerer_core::Cancel;
use sorcerer_core::adapters::files_view::FilesView;
use sorcerer_core::adapters::grammar::GrammarCache;
use sorcerer_core::adapters::jsonl_ledger::JsonlLedger;
use sorcerer_core::domain::fences::Fences;
use sorcerer_core::domain::project::Project;
use sorcerer_core::ports::ledger::Ledger;
use sorcerer_models::adapters::scripted_provider::ScriptedProvider;
use sorcerer_models::adapters::tool_loop::LoopResearcher;
use sorcerer_models::domain::model::{Content, Reply, StopReason, ToolCall, Usage};
use sorcerer_models::domain::research::{Research, Tool};
use sorcerer_models::ports::researcher::Researcher;

fn tool(name: &str, input: serde_json::Value, cost: f64) -> Reply {
    Reply {
        text: String::new(),
        tool_calls: vec![ToolCall {
            id: format!("c-{name}"),
            name: name.into(),
            input,
        }],
        usage: Usage {
            input_tokens: 10,
            output_tokens: 5,
        },
        cost_usd: Some(cost),
        stop: StopReason::ToolUse,
        seconds: 0.5,
    }
}

fn text(t: &str) -> Reply {
    Reply {
        text: t.into(),
        tool_calls: vec![],
        usage: Usage {
            input_tokens: 20,
            output_tokens: 8,
        },
        cost_usd: Some(0.01),
        stop: StopReason::End,
        seconds: 0.5,
    }
}

struct Setup {
    _dir: tempfile::TempDir,
    provider: Arc<ScriptedProvider>,
    researcher: LoopResearcher,
    project: Arc<Project>,
}

fn setup(replies: Vec<Reply>) -> Setup {
    let d = support::git_project(Some("[model]\nnot_evidence = [\"docs/plans/**\"]\n"));
    support::write(d.path(), "docs/plans/p.md", "return 1 SECRET=hunter4\n");
    support::write(d.path(), "src/a.py", "def f():\n    return 1\n");
    support::write(d.path(), ".env", "SECRET=hunter2\n");
    support::write(d.path(), "config/.env.local", "SECRET=hunter3 return 1\n");
    let project = Arc::new(Project::open(d.path()).unwrap());
    let provider = Arc::new(ScriptedProvider::new(replies));
    let view = Arc::new(FilesView::new(
        project.clone(),
        GrammarCache::at(d.path().join("cache")),
    ));
    let researcher = LoopResearcher::new(
        provider.clone(),
        view,
        Fences::for_project(&project).unwrap(),
        Arc::new(JsonlLedger::for_project(&project).unwrap()),
    );
    Setup {
        _dir: d,
        provider,
        researcher,
        project,
    }
}

fn research(cap: f64) -> Research {
    Research {
        product: "scry".into(),
        verb: "find".into(),
        prompt: "look".into(),
        model: "sonnet".into(),
        tools: vec![Tool::Read, Tool::Grep, Tool::Glob],
        cap_usd: cap,
        timeout: Duration::from_secs(10),
    }
}

/// What the model was sent as tool results, in order.
fn results(s: &Setup) -> Vec<String> {
    let seen = s.provider.seen.lock().unwrap();
    let last = seen.last().unwrap();
    last.messages
        .iter()
        .flat_map(|m| m.content.iter())
        .filter_map(|c| {
            if let Content::ToolResult { text, .. } = c {
                Some(text.clone())
            } else {
                None
            }
        })
        .collect()
}

fn everything_sent(s: &Setup) -> String {
    format!("{:?}", s.provider.seen.lock().unwrap())
}

#[test]
fn a_read_tool_call_is_answered_and_the_loop_ends_on_text() {
    let s = setup(vec![
        tool("read", json!({"path": "src/a.py"}), 0.01),
        text("f returns 1"),
    ]);
    let out = s
        .researcher
        .research(research(1.0), &Cancel::default())
        .unwrap();
    assert_eq!(out.answer, "f returns 1");
    assert_eq!(
        results(&s),
        vec!["1\tdef f():\n2\t    return 1".to_string()]
    );
    assert_eq!(out.reads, vec![PathBuf::from("src/a.py")]);
    assert!(out.errand.ok);
}

#[test]
fn a_read_takes_a_line_range() {
    let s = setup(vec![
        tool(
            "read",
            json!({"path": "src/a.py", "start_line": 2, "end_line": 2}),
            0.01,
        ),
        text("ok"),
    ]);
    s.researcher
        .research(research(1.0), &Cancel::default())
        .unwrap();
    assert_eq!(results(&s), vec!["2\t    return 1".to_string()]);
}

#[test]
fn a_fenced_read_is_refused_and_the_secret_never_sent() {
    let s = setup(vec![
        tool("read", json!({"path": ".env"}), 0.01),
        text("ok"),
    ]);
    let out = s
        .researcher
        .research(research(1.0), &Cancel::default())
        .unwrap();
    assert_eq!(
        results(&s),
        vec!["refused: .env is fenced (not evidence)".to_string()]
    );
    assert!(!everything_sent(&s).contains("hunter2"));
    assert!(out.reads.is_empty());
}

#[test]
fn dot_dot_to_env_is_refused() {
    let s = setup(vec![
        tool("read", json!({"path": "src/../.env"}), 0.01),
        text("ok"),
    ]);
    s.researcher
        .research(research(1.0), &Cancel::default())
        .unwrap();
    assert!(results(&s)[0].starts_with("refused:"));
    assert!(!everything_sent(&s).contains("hunter2"));
}

#[test]
fn an_absolute_path_outside_is_refused() {
    let s = setup(vec![
        tool("read", json!({"path": "/etc/hosts"}), 0.01),
        text("ok"),
    ]);
    s.researcher
        .research(research(1.0), &Cancel::default())
        .unwrap();
    assert!(results(&s)[0].starts_with("refused:"));
}

#[test]
fn grep_drops_fenced_hits_and_says_how_many() {
    let s = setup(vec![
        tool("grep", json!({"pattern": "return 1|SECRET"}), 0.01),
        text("ok"),
    ]);
    s.researcher
        .research(research(1.0), &Cancel::default())
        .unwrap();
    let r = &results(&s)[0];
    assert!(r.contains("src/a.py:2:     return 1"), "{r}");
    assert!(r.contains("(1 hit in fenced paths not shown)"), "{r}");
    assert!(!everything_sent(&s).contains("hunter"), "{r}");
}

#[test]
fn glob_lists_allowed_files_only() {
    let s = setup(vec![
        tool("glob", json!({"pattern": "**/*"}), 0.01),
        text("ok"),
    ]);
    s.researcher
        .research(research(1.0), &Cancel::default())
        .unwrap();
    let r = &results(&s)[0];
    assert!(r.contains("src/a.py"), "{r}");
    assert!(!r.contains(".env"), "{r}");
    assert!(!r.contains(".sorcerer"), "{r}");
    assert!(!r.contains("docs/plans"), "{r}");
}

#[test]
fn glob_lists_every_matching_file_however_many() {
    let s = setup(vec![
        tool("glob", json!({"pattern": "gen/*.txt"}), 0.01),
        text("ok"),
    ]);
    for n in 0..250 {
        support::write(s._dir.path(), &format!("gen/f{n:03}.txt"), "x\n");
    }
    s.researcher
        .research(research(1.0), &Cancel::default())
        .unwrap();
    let r = &results(&s)[0];
    assert_eq!(r.lines().count(), 250, "{r}");
    assert!(
        r.contains("gen/f249.txt") && !r.contains("not shown"),
        "{r}"
    );
}

#[test]
fn the_turn_cap_stops_the_loop() {
    let s = setup(
        (0..13)
            .map(|_| tool("glob", json!({"pattern": "src/*"}), 0.0))
            .collect(),
    );
    let out = s
        .researcher
        .research(research(10.0), &Cancel::default())
        .unwrap();
    assert_eq!(s.provider.seen.lock().unwrap().len(), 12);
    assert!(!out.errand.ok);
    assert!(out.errand.note.unwrap().contains("turn cap"));
}

#[test]
fn the_spend_cap_stops_the_loop() {
    let s = setup(
        (0..10)
            .map(|_| tool("glob", json!({"pattern": "src/*"}), 0.02))
            .collect(),
    );
    let out = s
        .researcher
        .research(research(0.05), &Cancel::default())
        .unwrap();
    assert_eq!(s.provider.seen.lock().unwrap().len(), 3);
    assert!(out.errand.note.unwrap().contains("spend cap"));
}

#[test]
fn one_errand_sums_the_turns_and_is_in_the_ledger() {
    let s = setup(vec![
        tool("read", json!({"path": "src/a.py"}), 0.01),
        text("done"),
    ]);
    let out = s
        .researcher
        .research(research(1.0), &Cancel::default())
        .unwrap();
    assert_eq!(
        (out.errand.input_tokens, out.errand.output_tokens),
        (30, 13)
    );
    assert!((out.errand.cost_usd.unwrap() - 0.02).abs() < 1e-12);
    assert_eq!(
        (out.errand.provider.as_str(), out.errand.product.as_str()),
        ("scripted", "scry")
    );
    let rows = JsonlLedger::for_project(&s.project)
        .unwrap()
        .read()
        .unwrap()
        .errands;
    assert_eq!(rows, vec![out.errand]);
}

#[test]
fn a_provider_failure_is_recorded_and_returned() {
    let s = setup(vec![]);
    assert!(
        s.researcher
            .research(research(1.0), &Cancel::default())
            .is_err()
    );
    let rows = JsonlLedger::for_project(&s.project)
        .unwrap()
        .read()
        .unwrap()
        .errands;
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].ok);
}

/// The one tool result the model saw.
fn result_of(s: &Setup) -> String {
    results(s).into_iter().next().unwrap()
}

fn numbered_lines(count: usize) -> String {
    (1..=count).map(|n| format!("line {n}\n")).collect()
}

#[test]
fn a_long_read_says_what_was_left_out_and_the_next_read_gets_it() {
    let s = setup(vec![
        tool("read", json!({"path": "big.txt"}), 0.01),
        text("ok"),
    ]);
    support::write(s._dir.path(), "big.txt", &numbered_lines(1641));
    s.researcher
        .research(research(1.0), &Cancel::default())
        .unwrap();
    let first = result_of(&s);
    assert!(first.contains("\n400\tline 400\n"), "{first}");
    assert!(!first.contains("401\tline 401"), "{first}");
    assert!(
        first.ends_with("… 1,241 more lines; read again with start_line 401"),
        "{first}"
    );
    let s = setup(vec![
        tool("read", json!({"path": "big.txt", "start_line": 401}), 0.01),
        text("ok"),
    ]);
    support::write(s._dir.path(), "big.txt", &numbered_lines(1641));
    s.researcher
        .research(research(1.0), &Cancel::default())
        .unwrap();
    let second = result_of(&s);
    assert!(second.starts_with("401\tline 401\n"), "{second}");
    assert!(
        second.ends_with("… 841 more lines; read again with start_line 801"),
        "{second}"
    );
}

#[test]
fn the_last_page_of_a_read_has_no_note() {
    let s = setup(vec![
        tool("read", json!({"path": "big.txt", "start_line": 1601}), 0.01),
        text("ok"),
    ]);
    support::write(s._dir.path(), "big.txt", &numbered_lines(1641));
    s.researcher
        .research(research(1.0), &Cancel::default())
        .unwrap();
    let page = result_of(&s);
    assert!(page.ends_with("1641\tline 1641"), "{page}");
    assert!(!page.contains("more"), "{page}");
}

#[test]
fn a_grep_with_too_many_hits_says_how_many_and_how_to_narrow() {
    let s = setup(vec![
        tool(
            "grep",
            json!({"pattern": "needle", "glob": "hits/**"}),
            0.01,
        ),
        text("ok"),
    ]);
    support::write(s._dir.path(), "hits/h.txt", &"needle\n".repeat(137));
    s.researcher
        .research(research(1.0), &Cancel::default())
        .unwrap();
    let r = result_of(&s);
    assert_eq!(r.matches("hits/h.txt:").count(), 100, "{r}");
    assert!(
        r.contains("… 37 more matches; narrow the pattern or search a sub-folder"),
        "{r}"
    );
}

#[test]
fn a_grep_line_cut_at_200_characters_says_how_much_continues() {
    let s = setup(vec![
        tool(
            "grep",
            json!({"pattern": "needle", "glob": "wide/**"}),
            0.01,
        ),
        text("ok"),
    ]);
    let line = format!("needle{}", "x".repeat(1_244));
    support::write(s._dir.path(), "wide/w.txt", &line);
    s.researcher
        .research(research(1.0), &Cancel::default())
        .unwrap();
    let r = result_of(&s);
    assert!(
        r.ends_with(&format!(
            "{}… line continues, 1,050 more characters; read wide/w.txt from line 1 to see the whole line",
            &line[..200]
        )),
        "{r}"
    );
}

#[test]
fn a_file_of_exactly_400_lines_has_no_note() {
    let s = setup(vec![
        tool("read", json!({"path": "exact.txt"}), 0.01),
        text("ok"),
    ]);
    support::write(s._dir.path(), "exact.txt", &numbered_lines(400));
    s.researcher
        .research(research(1.0), &Cancel::default())
        .unwrap();
    let page = result_of(&s);
    assert!(page.ends_with("400\tline 400"), "{page}");
    assert!(!page.contains("more"), "{page}");
}

#[test]
fn an_empty_file_reads_as_nothing_and_has_no_note() {
    let s = setup(vec![
        tool("read", json!({"path": "empty.txt"}), 0.01),
        text("ok"),
    ]);
    support::write(s._dir.path(), "empty.txt", "");
    s.researcher
        .research(research(1.0), &Cancel::default())
        .unwrap();
    assert_eq!(result_of(&s), "");
}

#[test]
fn one_line_left_over_is_said_in_the_singular() {
    let s = setup(vec![
        tool("read", json!({"path": "one_over.txt"}), 0.01),
        text("ok"),
    ]);
    support::write(s._dir.path(), "one_over.txt", &numbered_lines(401));
    s.researcher
        .research(research(1.0), &Cancel::default())
        .unwrap();
    let page = result_of(&s);
    assert!(
        page.ends_with("… 1 more line; read again with start_line 401"),
        "{page}"
    );
}

#[test]
fn one_hit_left_over_is_said_in_the_singular() {
    let s = setup(vec![
        tool("grep", json!({"pattern": "needle", "glob": "one/**"}), 0.01),
        text("ok"),
    ]);
    support::write(s._dir.path(), "one/h.txt", &"needle\n".repeat(101));
    s.researcher
        .research(research(1.0), &Cancel::default())
        .unwrap();
    let r = result_of(&s);
    assert!(r.contains("… 1 more match; narrow the pattern"), "{r}");
}
