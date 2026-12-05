//! The command line over doubles: a task from the terminal, the log, the cost, the doctor, and
//! the helpers refusing to run by hand.

mod support;

use std::sync::Arc;

use lackey::cli::{Wiring, main_with};
use serde_json::json;
use sorcerer_core::adapters::env::MapEnv;
use support::{FixedClock, ScriptedAgent, Step, TempProject, read_whole};

const BOOKING: &str = "def handle(self):\n    delete(booking)\n";

fn wiring(script: Vec<Step>) -> Wiring {
    let agent = Arc::new(ScriptedAgent::playing(script));
    Wiring {
        agent: Arc::new(move |_| Ok(agent.clone())),
        clock: Arc::new(FixedClock::thanksgiving()),
    }
}

fn run(project: &TempProject, args: &[&str], wiring: &Wiring) -> (i32, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let args = std::iter::once("lackey")
        .chain(args.iter().copied())
        .map(Into::into)
        .collect();
    let code = main_with(
        args,
        &project.root,
        &MapEnv::default(),
        wiring,
        &mut out,
        &mut err,
    );
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

#[test]
fn a_question_from_the_terminal_goes_to_the_note_and_parks_the_task_for_lackey_answer() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let wiring = wiring(vec![
        Step::Tool(
            "ask",
            json!({ "question": "Port?", "options": ["port", "now()"], "default": "now()" }),
        ),
        Step::Finish(0.3),
    ]);
    let (code, out, err) = run(
        &project,
        &["src/cancel.txt:1", "Refuse late cancellations."],
        &wiring,
    );
    assert_eq!(code, 0, "{out}{err}");
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines[0].starts_with("note: "), "{out}");
    assert!(
        lines[1].starts_with("asked: Port? · answer with: lackey answer t"),
        "{out}"
    );
    assert!(
        lines[2].starts_with("lackey: paused with a question · refuse late cancellations"),
        "{out}"
    );
}

#[test]
fn a_task_from_the_terminal_writes_to_disk_and_prints_what_it_said() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let wiring = wiring(vec![
        read_whole("src/cancel.txt"),
        Step::Tool(
            "write_file",
            json!({ "path": "src/cancel.txt", "text": "refuse()\n" }),
        ),
        Step::Bash("make test"),
        Step::Tool("notify", json!({ "text": "refused" })),
        Step::Finish(0.3),
    ]);
    let (code, out, err) = run(
        &project,
        &["src/cancel.txt:1", "Refuse late cancellations."],
        &wiring,
    );
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(project.read("src/cancel.txt"), "refuse()\n");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "wrote src/cancel.txt");
    // a command is never allowed from the terminal
    assert_eq!(
        lines[1],
        "asked: lackey wants to run: make test [Allow once | Always for this project (make test) | Deny] → Deny"
    );
    assert_eq!(lines[2], "lackey: refused");
    assert!(
        lines[3].starts_with("lackey: done · refuse late cancellations · 1 file · $0.30"),
        "{out}"
    );

    let (code, out, _) = run(&project, &["log"], &wiring);
    assert_eq!(code, 0);
    assert!(out.contains("done"), "{out}");
    assert!(
        out.contains("src/cancel.txt:1  refuse late cancellations"),
        "{out}"
    );
    let (code, out, _) = run(&project, &["cost"], &wiring);
    assert_eq!(code, 0);
    assert!(
        out.starts_with("day         triage  answers  checks  tasks  cost"),
        "{out}"
    );
    assert!(
        out.contains("2026-11-26  0       0        0       1      $0.30"),
        "{out}"
    );
}

#[test]
fn a_task_needs_a_place_and_an_instruction() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let wiring = wiring(Vec::new());
    let (code, _, err) = run(&project, &["src/cancel.txt:1"], &wiring);
    assert_eq!(code, 2);
    assert!(
        err.contains("give an instruction after src/cancel.txt:1"),
        "{err}"
    );
    let (code, _, err) = run(&project, &["nowhere.txt:1", "do"], &wiring);
    assert_eq!(code, 2);
    assert!(err.contains("nowhere.txt cannot be read"), "{err}");
}

#[test]
fn the_helpers_refuse_to_run_by_hand_and_a_hook_never_fails() {
    let project = TempProject::with(&[]);
    let wiring = wiring(Vec::new());
    let (code, _, err) = run(&project, &["mcp"], &wiring);
    assert_eq!(code, 2);
    assert!(err.contains("LACKEY_PORT"), "{err}");
    let (code, out, _) = run(&project, &["hook", "post-tool-use"], &wiring);
    assert_eq!((code, out.as_str()), (0, ""));
}

#[test]
fn the_doctor_names_what_tasks_need() {
    let project = TempProject::with(&[]);
    let (_, out, _) = run(&project, &["doctor"], &wiring(Vec::new()));
    let names: Vec<&str> = out
        .lines()
        .map(|line| line.split_whitespace().next().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "claude", "provider", "jev", "config", "ledger", "records", "trust"
        ]
    );
    assert!(out.contains("JEV_API_KEY is not set"), "{out}");
    let jev = out.lines().find(|line| line.starts_with("jev")).unwrap();
    assert!(
        jev.contains(" warn ") && jev.contains("typesafe.ai"),
        "{jev}"
    );
    assert!(
        out.contains("$2.00 a task, $5.00 a day, $0.20 a day of triage"),
        "{out}"
    );
}

#[test]
fn a_doctor_warning_does_not_fail_the_doctor() {
    let project = TempProject::with(&[]);
    let (code, out, _) = run(&project, &["doctor"], &wiring(Vec::new()));
    let warned = out.lines().any(|line| line.contains(" warn "));
    let failed = out.lines().any(|line| line.contains(" FAIL "));
    assert!(warned, "{out}");
    assert_eq!(code, if failed { 2 } else { 0 }, "{out}");
}

#[test]
fn a_log_with_no_tasks_says_so() {
    let project = TempProject::with(&[]);
    let (code, out, err) = run(&project, &["log"], &wiring(Vec::new()));
    assert_eq!((code, out.as_str()), (0, ""));
    assert_eq!(err, "lackey: no tasks recorded yet\n");
}

/// Until an editor sends answers, the terminal does: `lackey answer <task> "text"` resumes a
/// waiting task's session with the answer, writes to the disk and prints what it said.
#[test]
fn lackey_answer_resumes_a_waiting_task_from_the_terminal() {
    use lackey::adapters::jsonl_task_store::JsonlTaskStore;
    use lackey::domain::session_spend::SessionSpend;
    use lackey::domain::task::{OpenQuestion, TaskRecord, TaskState};
    use lackey::ports::agent::{Session, SessionId};
    use lackey::ports::task_store::TaskStore;

    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let store = JsonlTaskStore::at(project.root.join(".sorcerer/state/lackey/tasks.jsonl"));
    let waiting = TaskRecord {
        state: TaskState::Waiting,
        session_id: Some("s-kept".into()),
        cost_usd: 0.5,
        session_spend: SessionSpend {
            reported_total: 0.5,
            counted_since: 0.0,
        },
        turns: 4,
        question: Some(OpenQuestion {
            id: "q1".into(),
            text: "Two hours, or one?".into(),
            options: Vec::new(),
            default: None,
            placed: Default::default(),
        }),
        ..TaskRecord::started(
            "t-waits",
            "Refuse late cancellations.",
            "src/cancel.txt",
            1,
            "2026-11-26T19:00:00Z".parse().unwrap(),
        )
    };
    store.append(&waiting).unwrap();
    let agent = Arc::new(ScriptedAgent::playing(vec![
        read_whole("src/cancel.txt"),
        Step::Tool(
            "write_file",
            json!({ "path": "src/cancel.txt", "text": "refuse_within(hours=2)\n" }),
        ),
        Step::Tool("notify", json!({ "text": "refused within two hours" })),
        Step::Finish(0.8),
    ]));
    let given = agent.clone();
    let wiring = Wiring {
        agent: Arc::new(move |_| Ok(given.clone())),
        clock: Arc::new(FixedClock::thanksgiving()),
    };
    let (code, out, err) = run(&project, &["answer", "t-waits", "two hours"], &wiring);

    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(project.read("src/cancel.txt"), "refuse_within(hours=2)\n");
    let request = agent.requests.lock().unwrap()[0].clone();
    assert_eq!(
        request.session,
        Session::Resumed(SessionId::parse("s-kept").unwrap())
    );
    assert!(request.prompt.contains("two hours"), "{}", request.prompt);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "wrote src/cancel.txt");
    assert_eq!(lines[1], "lackey: refused within two hours");
    assert!(lines[2].starts_with("lackey: done · refuse late cancellations · 1 file · $0.80"));

    let (code, out, _) = run(&project, &["answer", "t-waits", "again"], &wiring);
    assert_eq!(code, 1);
    assert_eq!(
        out.trim(),
        "lackey: task t-waits is not waiting for an answer (it is done)"
    );
}
