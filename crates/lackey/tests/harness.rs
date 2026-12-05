//! The `claude` adapter against a fake `claude` (`lackey-fake-claude`), which really starts
//! `lackey mcp` from `--mcp-config` and really runs `lackey hook` from `--settings`: the
//! flags, the stdin framing, a tool call reaching the editor through the MCP server and the
//! loopback port, the person's edits reaching the agent through the hook. No model is called.
//!
//! The same contract against the real `claude` is the user's by-hand run (see the internals
//! book, "To confirm against the real claude").

mod support;

use std::path::PathBuf;
use std::sync::Arc;

use lackey::adapters::claude_agent::ClaudeAgent;
use lackey::adapters::task_runner::TaskRunner;
use lackey::domain::task::TaskState;
use lackey::usecases::run_task::TaskOrder;
use serde_json::{Value, json};
use sorcerer_core::domain::config::ProviderConfig;
use sorcerer_core::domain::fences::Fences;
use support::{RecordingEditor, TempProject};
use tempfile::TempDir;

const BOOKING: &str = "def handle(self):\n    delete(booking)\n";

struct Fake {
    dir: TempDir,
}

impl Fake {
    fn new(script: Value) -> Fake {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join("script.json"), script.to_string()).unwrap();
        std::fs::create_dir(dir.path().join("sessions")).unwrap();
        Fake { dir }
    }

    /// The next run plays this script instead.
    fn rescript(&self, script: Value) {
        std::fs::write(self.file("script.json"), script.to_string()).unwrap();
    }

    /// Runs the fake by itself with these arguments and one user message: its output lines.
    fn play(&self, args: &[&str]) -> Vec<Value> {
        let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_lackey-fake-claude"))
            .args(args)
            .envs(self.envs())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let line = lackey::adapters::claude_agent::user_message_line("go");
        std::io::Write::write_all(
            &mut child.stdin.take().unwrap(),
            format!("{line}\n").as_bytes(),
        )
        .unwrap();
        let output = child.wait_with_output().unwrap();
        String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn envs(&self) -> Vec<(String, String)> {
        [
            "SCRIPT:script.json",
            "ARGS:args",
            "STDIN:stdin",
            "LOG:log",
            "TOKEN:token",
            "SESSIONS:sessions",
        ]
        .iter()
        .map(|pair| {
            let (var, file) = pair.split_once(':').unwrap();
            (
                format!("FAKE_LACKEY_{var}"),
                self.file(file).to_string_lossy().into_owned(),
            )
        })
        .collect()
    }

    fn args(&self) -> Vec<String> {
        std::fs::read_to_string(self.file("args"))
            .unwrap()
            .lines()
            .map(String::from)
            .collect()
    }

    fn log(&self) -> Vec<Value> {
        std::fs::read_to_string(self.file("log"))
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
}

fn agent(project: &TempProject, fake: &Fake) -> ClaudeAgent {
    agent_fencing(project, fake, &[])
}

/// The agent with the project's `[model] not_evidence` entries as well.
fn agent_fencing(project: &TempProject, fake: &Fake, not_evidence: &[&str]) -> ClaudeAgent {
    let settings = ProviderConfig {
        runner: Some(PathBuf::from(env!("CARGO_BIN_EXE_lackey-fake-claude"))),
        ..ProviderConfig::default()
    };
    let not_evidence: Vec<String> = not_evidence.iter().map(|entry| entry.to_string()).collect();
    let fences = Fences::new(project.root.clone(), &not_evidence).unwrap();
    ClaudeAgent::new(
        &settings,
        PathBuf::from(env!("CARGO_BIN_EXE_lackey")),
        fences,
    )
    .with_env(fake.envs())
}

fn order() -> TaskOrder {
    TaskOrder {
        instruction: "Refuse late cancellations.".into(),
        file: "src/cancel.txt".into(),
        text: BOOKING.into(),
        line: 1,
        unsaved: Vec::new(),
    }
}

#[test]
fn a_task_runs_on_the_fake_claude_through_the_real_mcp_server_and_hooks() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let fake = Fake::new(json!({
        "cost": 0.42,
        "session": "s-harness",
        "steps": [
            { "builtin": "Read", "input": { "file_path": "src/cancel.txt" } },
            { "tool": "write_file", "arguments": { "path": "src/cancel.txt", "text": "def handle(self):\n    refuse()\n" } },
            { "bash": "make test" },
            { "tool": "notify", "arguments": { "text": "done: late cancellations refused" } },
        ],
    }));
    let editor = Arc::new(RecordingEditor::at(&project.root).answering(&["Allow once"]));
    let agent = Arc::new(agent(&project, &fake));
    let runner = TaskRunner::open(project.deps(editor.clone(), agent)).unwrap();
    let record = runner.run(&order()).unwrap();

    assert_eq!(record.state, TaskState::Done, "{record:?}");
    assert_eq!(record.cost_usd, 0.42);
    assert_eq!(record.session_id.as_deref(), Some("s-harness"));
    assert_eq!(
        editor.buffer("src/cancel.txt").as_deref(),
        Some("def handle(self):\n    refuse()\n")
    );
    assert!(
        editor
            .shown()
            .contains(&"notify: lackey: done: late cancellations refused".to_string())
    );
    let log = fake.log();
    let written = log
        .iter()
        .find(|entry| entry["tool"] == "write_file")
        .unwrap();
    assert_eq!(
        written["result"]["text"],
        "written: src/cancel.txt (in the editor, unsaved)"
    );
    let permission = log
        .iter()
        .find(|entry| entry.get("permission").is_some())
        .unwrap();
    let behavior: Value =
        serde_json::from_str(permission["permission"]["text"].as_str().unwrap()).unwrap();
    assert_eq!(behavior["behavior"], "allow");
    assert_eq!(
        editor.asked.lock().unwrap()[0].question,
        "lackey wants to run: make test"
    );
    // a quiet editor: every hook after a tool call printed nothing
    let hooks: Vec<&Value> = log
        .iter()
        .filter(|entry| entry["hook"] == "PostToolUse")
        .collect();
    assert_eq!(hooks.len(), 4);
    assert!(hooks.iter().all(|hook| hook["output"] == ""), "{hooks:?}");
}

/// What slice 0 measured of the real `claude`, played by the fake: one session id across
/// resumes, the session's cost reported as its running total, the turns per run, and no tool
/// allowed by what the session remembers.
#[test]
fn the_fake_claude_keeps_one_session_id_across_resumes() {
    let write = json!({ "tool": "write_file", "arguments": { "path": "a.txt", "text": "a" } });
    let fake = Fake::new(json!({ "session": "s-kept", "cost": 0.0032, "steps": [write] }));
    let allowed = ["--allowedTools", "mcp__lackey__*,Read"];
    let first = fake.play(&allowed);
    fake.rescript(
        json!({ "session": "s-other", "cost": 0.0008, "steps": [write, { "text": "ok" }] }),
    );
    let resumed = fake.play(&[&allowed[..], &["--resume", "s-kept"]].concat());
    let unfenced = fake.play(&["--resume", "s-kept"]);

    let ids = |lines: &[Value]| -> Vec<String> {
        lines
            .iter()
            .filter_map(|line| line["session_id"].as_str().map(String::from))
            .collect()
    };
    let result = |lines: &[Value]| lines.last().unwrap().clone();
    assert_eq!(ids(&first), ["s-kept", "s-kept"]);
    assert_eq!(ids(&resumed), ["s-kept", "s-kept"]);
    assert_eq!(result(&first)["total_cost_usd"], 0.0032);
    assert!((result(&resumed)["total_cost_usd"].as_f64().unwrap() - 0.0040).abs() < 1e-9);
    assert_eq!(result(&first)["num_turns"], 1);
    assert_eq!(result(&resumed)["num_turns"], 2);
    assert_eq!(result(&resumed)["permission_denials"], json!([]));
    let denied = &result(&unfenced)["permission_denials"];
    assert_eq!(
        denied[0]["tool_name"], "mcp__lackey__write_file",
        "{denied}"
    );
    assert!(fake.play(&["--resume", "s-never"]).is_empty());
}

#[test]
fn the_flags_and_the_first_message_are_the_designs() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let fake = Fake::new(json!({ "steps": [] }));
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let runner = TaskRunner::open(project.deps(editor, Arc::new(agent(&project, &fake)))).unwrap();
    runner.run(&order()).unwrap();
    let args = fake.args();
    let after = |flag: &str| args[args.iter().position(|a| a == flag).unwrap() + 1].clone();
    assert_eq!(args[0], "-p");
    assert_eq!(after("--output-format"), "stream-json");
    assert_eq!(after("--input-format"), "stream-json");
    assert!(args.contains(&"--verbose".to_string()));
    assert!(args.contains(&"--include-partial-messages".to_string()));
    assert!(args.contains(&"--strict-mcp-config".to_string()));
    assert_eq!(after("--model"), "sonnet");
    assert_eq!(after("--max-budget-usd"), "2");
    assert_eq!(after("--max-turns"), "60");
    assert_eq!(after("--setting-sources"), "");
    assert_eq!(after("--permission-prompt-tool"), "mcp__lackey__permission");
    let settings: Value = serde_json::from_str(&after("--settings")).unwrap();
    let deny = settings["permissions"]["deny"].as_array().unwrap();
    for tool in [
        "Edit",
        "Write",
        "MultiEdit",
        "NotebookEdit",
        "AskUserQuestion",
    ] {
        assert!(deny.contains(&json!(tool)), "{tool}");
    }
    // the way back is in the child's environment, never on its command line (world-readable)
    let token = std::fs::read_to_string(fake.file("token")).unwrap();
    assert_eq!(token.len(), 32, "{token}");
    for arg in &args {
        assert!(!arg.contains(&token), "the token is in {arg}");
    }
    let stdin: Value =
        serde_json::from_str(&std::fs::read_to_string(fake.file("stdin")).unwrap()).unwrap();
    assert_eq!(stdin["type"], "user");
    assert_eq!(stdin["message"]["role"], "user");
    assert!(
        stdin["message"]["content"]
            .as_str()
            .unwrap()
            .contains("Refuse late cancellations.")
    );
}

#[test]
fn the_fake_claudes_partial_lines_reach_the_status_line() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let text = "x = 1\n".repeat(40);
    let fake = Fake::new(json!({
        "steps": [{
            "builtin": "Write",
            "input": { "file_path": "src/gen.py", "content": text },
            "pause_ms": 30,
        }],
    }));
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let runner =
        TaskRunner::open(project.deps(editor.clone(), Arc::new(agent(&project, &fake)))).unwrap();
    runner.run(&order()).unwrap();
    let lines = editor.progress.lock().unwrap().clone();
    let said = |part: &str| lines.iter().any(|line| line.contains(part));
    assert!(said("thinking"), "{lines:#?}");
    // the lines so far, while the file is being written (the fragments take over a second;
    // a slow machine may first tell `(1 line)`)
    assert!(said("writing gen.py ("), "{lines:#?}");
    // the agent's full call replaces them with the plain line
    let last_write = lines
        .iter()
        .rposition(|line| line.contains("writing gen.py"));
    assert!(
        last_write.is_some_and(|at| !lines[at].contains("lines)")),
        "{lines:#?}"
    );
}

/// The gap the real `claude` 2.1.331 showed: it ran `cat`, `grep -r` and `git show` unasked as
/// read-only commands, and `grep -r KEY .` printed `.env`. Every command must reach the
/// permission tool, and every fence must be a deny rule for the file tools.
#[test]
fn every_command_reaches_the_permission_tool_and_every_fence_is_a_deny_rule() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let fake = Fake::new(json!({
        "steps": [
            { "bash": "cat src/cancel.txt" },
            { "bash": "grep -r KEY ." },
            { "bash": "git show HEAD:.env" },
        ],
    }));
    let editor = Arc::new(RecordingEditor::at(&project.root).answering(&["Allow once", "Deny"]));
    let agent = Arc::new(agent_fencing(&project, &fake, &["secrets"]));
    let runner = TaskRunner::open(project.deps(editor.clone(), agent)).unwrap();
    runner.run(&order()).unwrap();

    let log = fake.log();
    assert!(
        log.iter().all(|entry| entry.get("ran_unasked").is_none()),
        "{log:?}"
    );
    let answers: Vec<Value> = log
        .iter()
        .filter_map(|entry| entry["permission"]["text"].as_str())
        .map(|text| serde_json::from_str(text).unwrap())
        .collect();
    assert_eq!(answers.len(), 3, "{log:?}");
    assert_eq!(answers[0]["behavior"], "allow");
    assert_eq!(answers[1]["behavior"], "deny");
    assert_eq!(answers[2]["behavior"], "deny");
    assert!(
        answers[2]["message"]
            .as_str()
            .unwrap()
            .contains(".env is fenced")
    );
    // the fenced command is refused before the person is asked
    assert_eq!(editor.asked.lock().unwrap().len(), 2);

    let args = fake.args();
    let after = |flag: &str| args[args.iter().position(|a| a == flag).unwrap() + 1].clone();
    let settings: Value = serde_json::from_str(&after("--settings")).unwrap();
    let permissions = &settings["permissions"];
    assert_eq!(permissions["ask"], json!(["Bash", "PowerShell", "Monitor"]));
    assert_eq!(permissions["blockReadsOutsideWorkingDirectories"], true);
    let deny = permissions["deny"].as_array().unwrap();
    for rule in [
        "Read(./**/.env*)",
        "Read(./.env*)",
        "Read(./.sorcerer/state/**)",
        "Read(./.sorcerer/state)",
        "Read(./.git/**)",
        "Read(./.git)",
        "Read(./secrets)",
        "Read(./secrets/**)",
    ] {
        assert!(deny.contains(&json!(rule)), "{rule}: {deny:?}");
    }
    // only the tools' memory is fenced in `.sorcerer/`: the notes, config and spellbook are read
    assert!(
        !deny
            .iter()
            .filter_map(Value::as_str)
            .any(|rule| rule.starts_with("Read(./.sorcerer")
                && !rule.starts_with("Read(./.sorcerer/state")),
        "{deny:?}"
    );
    let mut once: Vec<&str> = deny.iter().filter_map(Value::as_str).collect();
    once.sort_unstable();
    once.dedup();
    assert_eq!(once.len(), deny.len(), "each rule once: {deny:?}");
    let allowed: Vec<String> = after("--allowedTools")
        .split(',')
        .map(String::from)
        .collect();
    for asked in ["Bash", "PowerShell", "Monitor", "*"] {
        assert!(
            !allowed
                .iter()
                .any(|tool| tool == asked || tool.starts_with(&format!("{asked}("))),
            "{asked} must be asked about: {allowed:?}"
        );
    }
    for flag in [
        "--dangerously-skip-permissions",
        "--allow-dangerously-skip-permissions",
        "--permission-mode",
        "--permission-prompts",
        "--disallowedTools",
        "--tools",
    ] {
        assert!(!args.contains(&flag.to_string()), "{flag}");
    }
}

/// The person's ruling: *always* remembers the exact command line, so a search allowed always
/// (`grep foo src/`) never lets a recursive one (`grep -r KEY .`) run, and a tree reader is
/// never offered *always*.
#[test]
fn a_search_allowed_always_does_not_let_a_recursive_search_run() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let fake = Fake::new(json!({
        "steps": [
            { "bash": "grep foo src/" },
            { "bash": "grep foo src/" },
            { "bash": "grep -r KEY ." },
        ],
    }));
    let editor = Arc::new(
        RecordingEditor::at(&project.root)
            .answering(&["Always for this project (grep foo src/)", "Deny"]),
    );
    let runner =
        TaskRunner::open(project.deps(editor.clone(), Arc::new(agent(&project, &fake)))).unwrap();
    runner.run(&order()).unwrap();

    let answers: Vec<String> = fake
        .log()
        .iter()
        .filter_map(|entry| entry["permission"]["text"].as_str())
        .map(|text| serde_json::from_str::<Value>(text).unwrap()["behavior"].to_string())
        .collect();
    assert_eq!(answers, [r#""allow""#, r#""allow""#, r#""deny""#]);
    let asked = editor.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[1].question, "lackey wants to run: grep -r KEY .");
    assert_eq!(asked[1].options, ["Allow once", "Deny"]);
}

/// Bug #16 through the real hook: claude's `PostToolUse` input says which lines a `Read`
/// showed. A read of a part of the file does not let `write_file` replace it; a whole read does.
#[test]
fn a_write_after_a_partial_read_is_refused_and_after_a_whole_read_lands() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let fake = Fake::new(json!({
        "steps": [
            { "builtin": "Read", "input": { "file_path": "src/cancel.txt", "offset": 2, "limit": 1 } },
            { "tool": "write_file", "arguments": { "path": "src/cancel.txt", "text": "PLACEHOLDER" } },
            { "builtin": "Read", "input": { "file_path": "src/cancel.txt" } },
            { "tool": "write_file", "arguments": { "path": "src/cancel.txt", "text": "def handle(self):\n    refuse()\n" } },
        ],
    }));
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let runner =
        TaskRunner::open(project.deps(editor.clone(), Arc::new(agent(&project, &fake)))).unwrap();
    runner.run(&order()).unwrap();
    let writes: Vec<Value> = fake
        .log()
        .into_iter()
        .filter(|entry| entry["tool"] == "write_file")
        .map(|entry| entry["result"].clone())
        .collect();
    assert_eq!(writes[0]["is_error"], true, "{writes:?}");
    assert!(
        writes[0]["text"]
            .as_str()
            .unwrap()
            .starts_with("refused: src/cancel.txt: write_file replaces the whole file"),
        "{writes:?}"
    );
    assert_eq!(
        writes[1]["text"],
        "written: src/cancel.txt (in the editor, unsaved)"
    );
    assert_eq!(
        editor.buffer("src/cancel.txt").as_deref(),
        Some("def handle(self):\n    refuse()\n")
    );
}

/// A subagent's whole `Read` puts the file in the subagent's conversation, not the agent's: its
/// hook input says so (`agent_id`), and the agent's `write_file` is still refused.
#[test]
fn a_subagents_whole_read_does_not_let_the_agent_write_the_file() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let fake = Fake::new(json!({
        "steps": [
            { "builtin": "Read", "input": { "file_path": "src/cancel.txt" }, "subagent": true },
            { "tool": "write_file", "arguments": { "path": "src/cancel.txt", "text": "PLACEHOLDER" } },
        ],
    }));
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let runner =
        TaskRunner::open(project.deps(editor.clone(), Arc::new(agent(&project, &fake)))).unwrap();
    runner.run(&order()).unwrap();
    let written = fake
        .log()
        .into_iter()
        .find(|entry| entry["tool"] == "write_file")
        .unwrap();
    assert_eq!(written["result"]["is_error"], true, "{written:?}");
    assert_eq!(editor.buffer("src/cancel.txt"), None);
}

#[test]
fn the_persons_edits_reach_the_fake_through_the_hook() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let fake = Fake::new(json!({
        "steps": [
            { "builtin": "Read", "input": { "file_path": "src/cancel.txt" } },
            { "tool": "write_file", "arguments": { "path": "src/cancel.txt", "text": "class TooLate: pass\n" } },
            { "sleep_ms": 600 },
            { "builtin": "Read", "input": { "file_path": "src/cancel.txt" } },
        ],
    }));
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let runner =
        TaskRunner::open(project.deps(editor.clone(), Arc::new(agent(&project, &fake)))).unwrap();
    let started = runner.start(&order()).unwrap();
    let person = editor.clone();
    let typing = std::thread::spawn(move || {
        // after the write has landed, before the next tool call
        for _ in 0..200 {
            if person.buffer("src/cancel.txt").is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        person.person_edits("src/cancel.txt", "class TooLateToCancel: pass\n");
    });
    runner.follow(started);
    typing.join().unwrap();
    let log = fake.log();
    // the edit reaches the agent after the next tool call, whichever that is
    let fed = log
        .iter()
        .filter(|entry| entry["hook"] == "PostToolUse")
        .find_map(|entry| entry["output"].as_str().filter(|output| !output.is_empty()))
        .unwrap_or_else(|| panic!("no hook output in {log:?}"));
    let output: Value = serde_json::from_str(fed).unwrap();
    assert_eq!(output["hookSpecificOutput"]["hookEventName"], "PostToolUse");
    let context = output["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    assert!(
        context.contains("their edits are authoritative"),
        "{context}"
    );
    assert!(
        context.contains("+class TooLateToCancel: pass"),
        "{context}"
    );
}

#[test]
fn a_runner_that_is_not_there_fails_the_start() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let settings = ProviderConfig {
        runner: Some(project.root.join("no-such-claude")),
        ..ProviderConfig::default()
    };
    let agent = ClaudeAgent::new(
        &settings,
        PathBuf::from(env!("CARGO_BIN_EXE_lackey")),
        Fences::new(project.root.clone(), &[]).unwrap(),
    );
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let runner = TaskRunner::open(project.deps(editor, Arc::new(agent))).unwrap();
    let refused = runner.run(&order()).unwrap_err();
    assert!(
        refused
            .text()
            .starts_with("lackey: the task did not start:"),
        "{}",
        refused.text()
    );
}

/// S10: the server that runs the task is killed (here: nothing listens on its port, and the
/// agent's input is closed, as a dead server's end of the pipe is). The agent's next tool call
/// fails saying so and its MCP server exits; the hook after it stops the agent, so it plays
/// none of its later steps and ends well before its minute-long sleep would. The sleep is far
/// longer than the bound so the bound only measures starting four processes (the agent, its
/// MCP server, two hooks), which took over six seconds on a loaded Windows runner.
#[test]
fn an_agent_whose_server_has_ended_stops_after_its_next_tool_call() {
    use lackey::ports::agent::{Agent, NextEvent, Session, TaskRequest, WayBack};
    use std::time::{Duration, Instant};

    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let fake = Fake::new(json!({
        "steps": [
            { "tool": "notify", "arguments": { "text": "starting" } },
            { "builtin": "Read", "input": { "file_path": "src/cancel.txt" } },
            { "sleep_ms": 60_000 },
            { "tool": "write_file", "arguments": { "path": "src/cancel.txt", "text": "gone\n" } },
        ],
    }));
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    let request = TaskRequest {
        task: "t1".into(),
        prompt: "do it".into(),
        system: String::new(),
        model: "haiku".into(),
        budget_usd: 0.5,
        max_turns: 5,
        root: project.root.clone(),
        way_back: WayBack {
            port,
            token: "k".repeat(32),
        },
        session: Session::New,
    };
    let started = Instant::now();
    let mut running = agent(&project, &fake).start(&request).unwrap();
    running.close_input();
    while running.next_event(Duration::from_secs(10)) != NextEvent::Ended {
        assert!(
            started.elapsed() < Duration::from_secs(50),
            "it never ended"
        );
    }
    assert!(
        started.elapsed() < Duration::from_secs(30),
        "{:?}",
        started.elapsed()
    );

    let log = fake.log();
    let notify = log.iter().find(|entry| entry["tool"] == "notify").unwrap();
    assert_eq!(notify["result"]["is_error"], true, "{log:?}");
    assert!(
        notify["result"]["text"]
            .as_str()
            .unwrap()
            .contains("server has ended"),
        "{log:?}"
    );
    let hook: Value = serde_json::from_str(log[1]["output"].as_str().unwrap()).unwrap();
    assert_eq!(hook["continue"], false, "{log:?}");
    assert_eq!(log.len(), 2, "no step after the hook ran: {log:?}");
}

/// Parks a task that ran on its question, as an ask nobody answered leaves it.
fn park(runner: &TaskRunner, record: lackey::domain::task::TaskRecord) {
    use lackey::domain::task::{OpenQuestion, TaskRecord};
    let waiting = TaskRecord {
        state: TaskState::Waiting,
        question: Some(OpenQuestion {
            id: "q1".into(),
            text: "Refuse at two hours, or at one?".into(),
            options: Vec::new(),
            default: None,
            placed: Default::default(),
        }),
        ..record
    };
    runner.deps().tasks.append(&waiting).unwrap();
}

fn answer(task: &str, text: &str) -> lackey::usecases::run_task::ResumeOrder {
    lackey::usecases::run_task::ResumeOrder {
        task: task.into(),
        answer: text.into(),
        edits_since: None,
    }
}

/// The session file keeps the conversation and none of the launch settings (measured: a resume
/// without `--allowedTools` refused the write the first run was allowed). So a resumed run
/// gets every flag of a new one again, the fences among them, with only the budget and turns
/// left changed and `--resume` added; and its writes still land.
#[test]
fn a_resumed_task_passes_resume_and_every_fence_again() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let fake = Fake::new(json!({ "session": "s-harness", "cost": 0.40, "steps": [] }));
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let agent = Arc::new(agent_fencing(&project, &fake, &["secrets"]));
    let runner = TaskRunner::open(project.deps(editor.clone(), agent)).unwrap();
    let first = runner.run(&order()).unwrap();
    let new_args = fake.args();
    park(&runner, first.clone());
    fake.rescript(json!({ "cost": 0.25, "steps": [
        { "builtin": "Read", "input": { "file_path": "src/cancel.txt" } },
        { "tool": "write_file", "arguments": { "path": "src/cancel.txt", "text": "def handle(self):\n    refuse()\n" } },
    ] }));
    let resumed = runner.answer(&answer(&first.id, "at two hours")).unwrap();
    let resumed_args = fake.args();

    let at = resumed_args.iter().position(|a| a == "--resume").unwrap();
    assert_eq!(resumed_args[at + 1], "s-harness");
    let left_changed = |args: &[String]| -> Vec<String> {
        let mut args = args.to_vec();
        for flag in ["--max-budget-usd", "--max-turns"] {
            let value = args.iter().position(|a| a == flag).unwrap() + 1;
            args[value] = "(what is left)".into();
        }
        args
    };
    let without_resume = [&resumed_args[..at], &resumed_args[at + 2..]].concat();
    assert_eq!(left_changed(&without_resume), left_changed(&new_args));
    let after =
        |flag: &str| resumed_args[resumed_args.iter().position(|a| a == flag).unwrap() + 1].clone();
    assert_eq!(after("--max-budget-usd"), "1.6");
    let settings: Value = serde_json::from_str(&after("--settings")).unwrap();
    let deny = settings["permissions"]["deny"].as_array().unwrap();
    for rule in [
        "Edit",
        "Write",
        "AskUserQuestion",
        "Read(./.env*)",
        "Read(./secrets/**)",
    ] {
        assert!(deny.contains(&json!(rule)), "{rule}: {deny:?}");
    }
    assert_eq!(
        settings["permissions"]["ask"],
        json!(["Bash", "PowerShell", "Monitor"])
    );
    assert!(
        settings["hooks"]["PostToolUse"][0]["hooks"][0]["command"]
            .as_str()
            .unwrap()
            .ends_with("hook post-tool-use")
    );
    assert_eq!(after("--permission-prompt-tool"), "mcp__lackey__permission");
    assert!(after("--allowedTools").starts_with("mcp__lackey__*"));
    let mcp: Value = serde_json::from_str(&after("--mcp-config")).unwrap();
    assert_eq!(mcp["mcpServers"]["lackey"]["args"], json!(["mcp"]));

    // the write the fake would refuse without `--allowedTools` landed
    assert!(fake.log().iter().all(|entry| entry.get("denied").is_none()));
    assert_eq!(
        editor.buffer("src/cancel.txt").as_deref(),
        Some("def handle(self):\n    refuse()\n")
    );
    assert_eq!(resumed.state, TaskState::Done);
    assert!(
        (resumed.cost_usd - 0.65).abs() < 1e-9,
        "{}",
        resumed.cost_usd
    );
    let stdin: Value =
        serde_json::from_str(&std::fs::read_to_string(fake.file("stdin")).unwrap()).unwrap();
    assert!(
        stdin["message"]["content"]
            .as_str()
            .unwrap()
            .contains("They answered, in their words:\n\nat two hours")
    );
}

/// A resumed run gets `--include-partial-messages` with every other flag, so its line follows a
/// long write as a new run's does.
#[test]
fn a_resumed_run_still_asks_for_partial_messages() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let fake = Fake::new(json!({ "session": "s-partial", "cost": 0.10, "steps": [] }));
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let runner =
        TaskRunner::open(project.deps(editor.clone(), Arc::new(agent(&project, &fake)))).unwrap();
    let first = runner.run(&order()).unwrap();
    park(&runner, first.clone());
    fake.rescript(json!({ "cost": 0.20, "steps": [{
        "tool": "write_file",
        "arguments": { "path": "src/gen.py", "text": "x = 1\n".repeat(40) },
        "pause_ms": 30,
    }] }));
    runner.answer(&answer(&first.id, "go on")).unwrap();

    let resumed_args = fake.args();
    assert!(
        resumed_args.contains(&"--resume".to_string()),
        "{resumed_args:?}"
    );
    assert!(
        resumed_args.contains(&"--include-partial-messages".to_string()),
        "{resumed_args:?}"
    );
    let lines = editor.progress.lock().unwrap().clone();
    assert!(
        lines.iter().any(|line| line.contains("writing gen.py (")),
        "{lines:#?}"
    );
}

/// Claude Code deletes old sessions: the resume fails with claude's message on its error
/// output, and the task ends `done` with its answer offered as a new task.
#[test]
fn a_session_claude_no_longer_has_is_gone() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let fake = Fake::new(json!({ "session": "s-old", "cost": 0.40, "steps": [] }));
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let runner =
        TaskRunner::open(project.deps(editor.clone(), Arc::new(agent(&project, &fake)))).unwrap();
    let first = runner.run(&order()).unwrap();
    park(&runner, first.clone());
    std::fs::remove_file(fake.file("sessions").join("s-old.total")).unwrap();
    let record = runner.answer(&answer(&first.id, "at two hours")).unwrap();
    assert_eq!(record.state, TaskState::Done);
    assert_eq!(record.note.as_deref(), Some("session gone"));
    assert!((record.cost_usd - 0.40).abs() < 1e-9);
}

/// The words of a gone session are not measured. If the real `claude` says it another way, the
/// resumed run ends having said nothing on its output: the task keeps waiting with its
/// question, nothing is charged, and claude's own words are in the note and the message.
#[test]
fn a_gone_session_claude_words_another_way_leaves_the_task_waiting_in_claudes_words() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let fake = Fake::new(json!({ "session": "s-old", "cost": 0.40, "steps": [] }));
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let runner =
        TaskRunner::open(project.deps(editor.clone(), Arc::new(agent(&project, &fake)))).unwrap();
    let first = runner.run(&order()).unwrap();
    park(&runner, first.clone());
    std::fs::remove_file(fake.file("sessions").join("s-old.total")).unwrap();
    std::fs::write(
        fake.file("sessions").join("gone.text"),
        "Error: session s-old was not found\n",
    )
    .unwrap();
    let record = runner.answer(&answer(&first.id, "at two hours")).unwrap();
    assert_eq!(record.state, TaskState::Waiting);
    assert!(record.question.is_some());
    assert_eq!(
        record.note.as_deref(),
        Some("answer not taken: Error: session s-old was not found")
    );
    assert!((record.cost_usd - 0.40).abs() < 1e-9, "{}", record.cost_usd);
    let finished = editor.finished.lock().unwrap().clone();
    assert!(
        finished.last().unwrap().1.starts_with(
            "lackey: claude ended before it took your answer (Error: session s-old was not found) · nothing was spent"
        ),
        "{finished:?}"
    );
}
