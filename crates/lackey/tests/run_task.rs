//! A task end to end over the use cases: a scripted agent that calls back through the real
//! loopback port, an editor that records. No process is started and no model is called.

mod support;

use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use lackey::adapters::disk_editor::DiskEditor;
use lackey::adapters::notes_dir::NotesDir;
use lackey::adapters::task_runner::TaskRunner;
use lackey::domain::agent_event::{AgentEvent, Finished};
use lackey::domain::edits_text::FileEdit;
use lackey::domain::file_now::FileNow;
use lackey::domain::loopback_message::{LoopbackReply, RequestBody};
use lackey::domain::mediums::MarkSeverity;
use lackey::domain::placement::ReplyPlace;
use lackey::domain::plan::{Step as PlanStep, StepState};
use lackey::domain::seen_files::{FileRead, ReadCovers};
use lackey::domain::status::TaskProgress;
use lackey::domain::task::{FilesSettled, OpenQuestion, TaskRecord, TaskState};
use lackey::domain::token_cost::{Pricing, TokenUsage};
use lackey::ports::agent::{Session, SessionId};
use lackey::ports::editor::{Asked, Editor, PermissionAsk, TaskReply, Written};
use lackey::usecases::run_task::{LiveTask, TaskDeps, answer_request};
use lackey::usecases::run_task::{ResumeOrder, ResumeRefused, TaskOrder, TaskRefused};
use serde_json::{Value, json};
use sorcerer_core::domain::errand::Errand;
use sorcerer_models::adapters::anthropic::dearest_shipped_price;
use sorcerer_models::domain::decide::{Answer, Confidence, Question, Weighed};
use sorcerer_models::ports::decider::Decider;
use support::{
    MovableClock, RecordingEditor, ScriptedAgent, Step, StubJev, TempProject, read_whole, tool_use,
};

const BOOKING: &str = "def handle(self):\n    delete(booking)\n";

fn order() -> TaskOrder {
    TaskOrder {
        instruction: "Refuse late cancellations.".into(),
        file: "src/cancel.txt".into(),
        text: BOOKING.into(),
        line: 1,
        unsaved: Vec::new(),
    }
}

struct Run {
    project: TempProject,
    editor: Arc<RecordingEditor>,
    agent: Arc<ScriptedAgent>,
    record: lackey::domain::task::TaskRecord,
}

fn run(script: Vec<Step>, answers: &[&str]) -> Run {
    run_with(
        TempProject::with(&[("src/cancel.txt", BOOKING)]),
        script,
        answers,
        |_| {},
    )
}

fn run_with(
    project: TempProject,
    script: Vec<Step>,
    answers: &[&str],
    meanwhile: impl Fn(&RecordingEditor),
) -> Run {
    let editor = Arc::new(RecordingEditor::at(&project.root).answering(answers));
    meanwhile(&editor);
    let agent = Arc::new(ScriptedAgent::playing(script));
    let runner = TaskRunner::open(project.deps(editor.clone(), agent.clone())).unwrap();
    let record = runner.run(&order()).unwrap();
    Run {
        project,
        editor,
        agent,
        record,
    }
}

fn replies_text(agent: &ScriptedAgent) -> Vec<String> {
    agent
        .replies()
        .into_iter()
        .map(|reply| reply.text)
        .collect()
}

#[test]
fn an_agent_that_calls_back_before_its_start_returns_finds_its_task() {
    // the race CI's loaded machines hit: the first call came before the task was findable and
    // was answered `no task t…`, so the write never landed
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let agent = Arc::new(ScriptedAgent {
        plays_before_start_returns: true,
        ..ScriptedAgent::playing(vec![
            read_whole("src/cancel.txt"),
            Step::Tool(
                "write_file",
                json!({ "path": "src/cancel.txt", "text": "def handle(self):\n    refuse()\n" }),
            ),
            Step::Finish(0.2),
        ])
    });
    let runner = TaskRunner::open(project.deps(editor.clone(), agent.clone())).unwrap();
    let record = runner.run(&order()).unwrap();
    assert_eq!(
        replies_text(&agent),
        ["", "written: src/cancel.txt (in the editor, unsaved)"]
    );
    assert_eq!(record.state, TaskState::Done);
}

#[test]
fn an_agent_that_does_not_start_leaves_no_task_running() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let agent = Arc::new(ScriptedAgent {
        fails: true,
        ..ScriptedAgent::default()
    });
    let runner = TaskRunner::open(project.deps(editor, agent)).unwrap();
    assert!(runner.start(&order()).is_err());
    assert!(runner.all_live().is_empty());
}

#[test]
fn a_task_that_writes_a_file_lands_it_in_the_editor_and_finishes_done() {
    let run = run(
        vec![
            tool_use("Read", json!({ "file_path": "src/cancel.txt" })),
            read_whole("src/cancel.txt"),
            Step::Tool(
                "write_file",
                json!({ "path": "src/cancel.txt", "text": "def handle(self):\n    refuse()\n" }),
            ),
            Step::Hook,
            Step::Tool("notify", json!({ "text": "refused late cancellations" })),
            Step::Finish(0.71),
        ],
        &[],
    );
    assert_eq!(run.record.state, TaskState::Done);
    assert_eq!(run.record.cost_usd, 0.71);
    assert_eq!(run.record.files.len(), 1);
    assert_eq!(run.record.files[0].path, "src/cancel.txt");
    assert!(!run.record.files[0].new);
    assert_eq!(
        run.editor.buffer("src/cancel.txt").as_deref(),
        Some("def handle(self):\n    refuse()\n")
    );
    // the disk is the person's to save
    assert_eq!(run.project.read("src/cancel.txt"), BOOKING);
    assert_eq!(
        replies_text(&run.agent),
        [
            "",
            "written: src/cancel.txt (in the editor, unsaved)",
            "",
            "shown"
        ]
    );
    assert!(
        run.editor
            .shown()
            .contains(&"notify: lackey: refused late cancellations".to_string())
    );
    let progress = run.editor.progress.lock().unwrap().clone();
    assert!(
        progress
            .iter()
            .any(|line| line.contains("reading cancel.txt")),
        "{progress:?}"
    );
    let (record, done) = run.editor.finished.lock().unwrap()[0].clone();
    assert_eq!(record.id, run.record.id);
    assert!(
        done.starts_with("lackey: done · refuse late cancellations · 1 file · $0.71"),
        "{done}"
    );
    // the before-text is kept for undo, the ledger has the task, the record is the last line
    let journal = run
        .project
        .state(&format!("tasks/{}/journal.md", run.record.id));
    assert!(
        journal.contains("## write_file\n\nsrc/cancel.txt"),
        "{journal}"
    );
    assert_eq!(
        run.project
            .state(&format!("tasks/{}/before/src/cancel.txt", run.record.id)),
        BOOKING
    );
    let ledger =
        std::fs::read_to_string(run.project.root.join(".sorcerer/state/ledger.jsonl")).unwrap();
    let errand: Errand = serde_json::from_str(ledger.lines().last().unwrap()).unwrap();
    assert_eq!(
        (errand.product.as_str(), errand.verb.as_str()),
        ("lackey", "task")
    );
    assert!(
        run.project
            .state("tasks.jsonl")
            .lines()
            .last()
            .unwrap()
            .contains(r#""state":"done""#)
    );
}

#[test]
fn the_persons_edits_reach_the_agent_and_a_write_over_them_is_refused() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let agent = Arc::new(ScriptedAgent::playing(vec![
        read_whole("src/cancel.txt"),
        Step::Tool(
            "write_file",
            json!({ "path": "src/cancel.txt", "text": "class TooLate: pass\n" }),
        ),
        Step::Sleep(300),
        Step::Hook,
        Step::Tool(
            "edit_file",
            json!({ "path": "src/cancel.txt", "old": "pass\n", "new": "pass\nx = 1\n" }),
        ),
        Step::Finish(0.1),
    ]));
    let runner = TaskRunner::open(project.deps(editor.clone(), agent.clone())).unwrap();
    let started = runner.start(&order()).unwrap();
    let person = editor.clone();
    let typing = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        person.person_edits("src/cancel.txt", "class TooLateToCancel: pass\n");
    });
    let record = runner.follow(started);
    typing.join().unwrap();
    let replies = agent.replies();
    assert!(
        replies[2]
            .text
            .starts_with("The person changed these files"),
        "{:?}",
        replies[2]
    );
    assert!(
        replies[2].text.contains("+class TooLateToCancel: pass"),
        "{:?}",
        replies[2]
    );
    // the look moved with the hook: the edit builds on the person's text, so it lands
    assert_eq!(
        replies[3].text,
        "written: src/cancel.txt (in the editor, unsaved)"
    );
    assert_eq!(record.state, TaskState::Done);
    let journal = project.state(&format!("tasks/{}/journal.md", record.id));
    assert!(journal.contains("## edits fed"), "{journal}");
}

#[test]
fn a_write_the_person_moved_on_is_refused_with_the_text_now() {
    let run = run_with(
        TempProject::with(&[("src/cancel.txt", BOOKING)]),
        vec![
            read_whole("src/cancel.txt"),
            Step::Tool(
                "write_file",
                json!({ "path": "src/cancel.txt", "text": "one\n" }),
            ),
            Step::Sleep(200),
            Step::Tool(
                "write_file",
                json!({ "path": "src/cancel.txt", "text": "two\n" }),
            ),
            Step::Finish(0.1),
        ],
        &[],
        |_| {},
    );
    // nothing moved: both land
    assert_eq!(replies_text(&run.agent).len(), 3);
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let agent = Arc::new(ScriptedAgent::playing(vec![
        read_whole("src/cancel.txt"),
        Step::Tool(
            "write_file",
            json!({ "path": "src/cancel.txt", "text": "one\n" }),
        ),
        Step::Sleep(300),
        Step::Tool(
            "write_file",
            json!({ "path": "src/cancel.txt", "text": "two\n" }),
        ),
        Step::Finish(0.1),
    ]));
    let runner = TaskRunner::open(project.deps(editor.clone(), agent.clone())).unwrap();
    let started = runner.start(&order()).unwrap();
    let person = editor.clone();
    let typing = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(150));
        person.person_edits("src/cancel.txt", "mine\n");
    });
    runner.follow(started);
    typing.join().unwrap();
    let refused = &agent.replies()[2];
    assert!(refused.is_error);
    // the person's typing is unsaved, so a Read cannot show it: edit_file is the way
    assert!(
        refused.text.starts_with("refused: src/cancel.txt: the person's editor holds this file with changes not saved to the disk")
            && !refused.text.contains("Read it whole"),
        "{}",
        refused.text
    );
    assert!(
        refused.text.ends_with("Its text now:\nmine\n"),
        "{}",
        refused.text
    );
    assert_eq!(editor.buffer("src/cancel.txt").as_deref(), Some("mine\n"));
}

// Seen before written (lackey bug #16): `write_file` replaces a file only when the agent has
// seen all of its text in this run, by a whole `Read` of its own or by writing it. In the dry run
// a resumed task that had read 16 of a file's 161 lines wrote `PLACEHOLDER` over it.

/// A file of 161 numbered lines, as the dry run's `workout.rs` had.
fn workout() -> String {
    (1..=161).map(|n| format!("line {n}\n")).collect()
}

fn write_workout(text: &str) -> Step {
    Step::Tool(
        "write_file",
        json!({ "path": "src/workout.rs", "text": text }),
    )
}

fn with_workout() -> TempProject {
    TempProject::with(&[("src/cancel.txt", BOOKING), ("src/workout.rs", &workout())])
}

/// A task over a project holding `src/workout.rs`, on the recording editor.
fn run_over_workout(script: Vec<Step>) -> Run {
    run_with(with_workout(), script, &[], |_| {})
}

/// A task over `project` on the terminal's editor, which writes to the disk; the agent's replies.
fn run_on_the_disk(project: &TempProject, script: Vec<Step>) -> Vec<LoopbackReply> {
    let editor = Arc::new(DiskEditor::new(
        project.root.clone(),
        NotesDir::under(&project.root),
    ));
    let agent = Arc::new(ScriptedAgent::playing(script));
    let runner = TaskRunner::open(project.deps(editor, agent.clone())).unwrap();
    runner.run(&order()).unwrap();
    agent.replies()
}

fn assert_refused_as_not_read(reply: &LoopbackReply) {
    assert_refused_as_not_read_with(reply, &format!("Its text now:\n{}", workout()));
}

/// The same refusal, after one that showed the text: it is not sent again.
fn assert_refused_again_as_not_read(reply: &LoopbackReply) {
    assert_refused_as_not_read_with(reply, "Its text is the one an earlier refusal showed you.");
}

fn assert_refused_as_not_read_with(reply: &LoopbackReply, ending: &str) {
    assert!(reply.is_error, "{reply:?}");
    assert!(
        reply
            .text
            .starts_with("refused: src/workout.rs: write_file replaces the whole file"),
        "{}",
        reply.text
    );
    assert!(
        reply.text.contains("Read it whole with Read") && reply.text.contains("edit_file"),
        "{}",
        reply.text
    );
    assert!(reply.text.ends_with(ending), "{}", reply.text);
}

#[test]
fn a_write_over_a_file_the_agent_has_not_read_is_refused_with_its_text() {
    let run = run_over_workout(vec![write_workout("PLACEHOLDER"), Step::Finish(0.1)]);
    assert_refused_as_not_read(&run.agent.replies()[0]);
    assert_eq!(run.editor.buffer("src/workout.rs"), None);
    assert_eq!(run.project.read("src/workout.rs"), workout());
    assert!(run.record.files.is_empty());
    let journal = run
        .project
        .state(&format!("tasks/{}/journal.md", run.record.id));
    assert!(
        journal.contains("## write_file refused\n\nrefused: src/workout.rs"),
        "{journal}"
    );
    // the journal keeps the refusal, not the file's 161 lines
    assert!(journal.contains("(its text now: 161 lines, "), "{journal}");
    assert!(!journal.contains("line 161"), "{journal}");
}

/// The text a refusal hands over does not count as reading the file: claude can cut a long tool
/// result, and the agent would write over what it never got. Only a whole `Read` lets it write.
#[test]
fn from_the_terminal_a_refusals_text_does_not_count_and_a_whole_read_does() {
    let project = with_workout();
    let replies = run_on_the_disk(
        &project,
        vec![
            write_workout("PLACEHOLDER"),
            write_workout("PLACEHOLDER"),
            read_whole("src/workout.rs"),
            write_workout("fn main() {}\n"),
            Step::Finish(0.1),
        ],
    );
    assert_refused_as_not_read(&replies[0]);
    assert_refused_again_as_not_read(&replies[1]);
    // from the terminal the write is on the disk, and the answer says so
    assert_eq!(
        replies[3].text,
        "written: src/workout.rs (saved to the disk)"
    );
    assert_eq!(project.read("src/workout.rs"), "fn main() {}\n");
}

/// The dry run's own shape: 16 lines read of 161, then a whole-file write.
#[test]
fn a_write_after_a_partial_read_is_refused() {
    let run = run_over_workout(vec![
        Step::Read {
            path: "src/workout.rs".into(),
            start_line: 112,
            limit: Some(16),
        },
        write_workout("PLACEHOLDER"),
        Step::Finish(0.1),
    ]);
    assert_refused_as_not_read(&run.agent.replies()[1]);
    assert_eq!(run.editor.buffer("src/workout.rs"), None);
}

#[test]
fn a_write_after_a_whole_read_lands() {
    let run = run_over_workout(vec![
        read_whole("src/workout.rs"),
        write_workout("fn main() {}\n"),
        Step::Finish(0.1),
    ]);
    assert_eq!(
        replies_text(&run.agent),
        ["", "written: src/workout.rs (in the editor, unsaved)"]
    );
    assert_eq!(
        run.editor.buffer("src/workout.rs").as_deref(),
        Some("fn main() {}\n")
    );
}

/// Claude's `Read` names the file by its full path; one named relative to the root counts the
/// same.
#[test]
fn a_whole_read_named_relative_to_the_root_counts_too() {
    let read = FileRead {
        path: "src/workout.rs".into(),
        start_line: 1,
        lines_shown: 161,
        total_lines: 161,
        text: workout(),
        cut: false,
    };
    let run = run_over_workout(vec![
        Step::Request(RequestBody::Edits {
            event: "post-tool-use".into(),
            read: Some(read),
        }),
        write_workout("fn main() {}\n"),
        Step::Finish(0.1),
    ]);
    assert_eq!(
        replies_text(&run.agent),
        ["", "written: src/workout.rs (in the editor, unsaved)"]
    );
}

#[test]
fn a_new_file_needs_no_read_and_a_file_the_task_wrote_needs_no_second_read() {
    let run = run_over_workout(vec![
        Step::Tool(
            "write_file",
            json!({ "path": "src/new.rs", "text": "one\n" }),
        ),
        Step::Tool(
            "write_file",
            json!({ "path": "src/new.rs", "text": "two\n" }),
        ),
        Step::Finish(0.1),
    ]);
    assert_eq!(
        replies_text(&run.agent),
        [
            "written: src/new.rs (in the editor, unsaved)",
            "written: src/new.rs (in the editor, unsaved)"
        ]
    );
    assert_eq!(run.editor.buffer("src/new.rs").as_deref(), Some("two\n"));
}

/// A whole read is of the text then: once the file changes, a write over it is refused with the
/// text now, and that text does not count either. On the disk a new read can help, and the
/// refusal says so; in the editor, the person's unsaved change cannot be read, and the refusal
/// names edit_file alone.
#[test]
fn a_whole_read_of_text_that_changed_since_is_refused_with_the_text_now() {
    let project = with_workout();
    let root = project.root.clone();
    let replies = run_on_the_disk(
        &project,
        vec![
            read_whole("src/workout.rs"),
            Step::Do(Arc::new(move || {
                std::fs::write(root.join("src/workout.rs"), "mine\n").unwrap();
            })),
            write_workout("fn main() {}\n"),
            write_workout("fn main() {}\n"),
            read_whole("src/workout.rs"),
            write_workout("fn main() {}\n"),
            Step::Finish(0.1),
        ],
    );
    let changed = "refused: src/workout.rs changed since you last read or wrote it";
    assert!(replies[1].text.starts_with(changed), "{}", replies[1].text);
    assert!(
        replies[1].text.contains("Read it whole again"),
        "{}",
        replies[1].text
    );
    assert!(
        replies[1].text.ends_with("Its text now:\nmine\n"),
        "{}",
        replies[1].text
    );
    assert!(
        replies[2]
            .text
            .ends_with("Its text is the one an earlier refusal showed you."),
        "{}",
        replies[2].text
    );
    assert_eq!(
        replies[4].text,
        "written: src/workout.rs (saved to the disk)"
    );

    let project = with_workout();
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let person = editor.clone();
    let agent = Arc::new(ScriptedAgent::playing(vec![
        read_whole("src/workout.rs"),
        Step::Do(Arc::new(move || {
            person.person_edits("src/workout.rs", "mine\n");
        })),
        write_workout("fn main() {}\n"),
        Step::Finish(0.1),
    ]));
    let runner = TaskRunner::open(project.deps(editor.clone(), agent.clone())).unwrap();
    runner.run(&order()).unwrap();
    let refused = &agent.replies()[1];
    assert!(
        refused.text.starts_with("refused: src/workout.rs: the person's editor holds this file with changes not saved to the disk")
            && !refused.text.contains("Read it whole"),
        "{}",
        refused.text
    );
    assert_eq!(editor.buffer("src/workout.rs").as_deref(), Some("mine\n"));
}

/// The person's edit handed to the agent as a diff in the hook does not count as seeing the new
/// text (a long diff can be cut too): the next whole-file write is refused, and an `edit_file`
/// lands.
#[test]
fn a_diff_the_hook_hands_over_does_not_count_as_seeing_the_file() {
    let project = with_workout();
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let person = editor.clone();
    let agent = Arc::new(ScriptedAgent::playing(vec![
        read_whole("src/workout.rs"),
        write_workout("one\ntwo\n"),
        Step::Do(Arc::new(move || {
            person.person_edits("src/workout.rs", "one\nmine\n");
        })),
        Step::Hook,
        write_workout("one\ntwo\nthree\n"),
        edit_workout("mine\n", "mine\nthree\n"),
        Step::Finish(0.1),
    ]));
    let runner = TaskRunner::open(project.deps(editor.clone(), agent.clone())).unwrap();
    runner.run(&order()).unwrap();
    let replies = agent.replies();
    assert!(replies[2].text.contains("+mine"), "{:?}", replies[2]);
    assert!(replies[3].is_error, "{:?}", replies[3]);
    assert_eq!(
        replies[4].text,
        "written: src/workout.rs (in the editor, unsaved)"
    );
    assert_eq!(
        editor.buffer("src/workout.rs").as_deref(),
        Some("one\nmine\nthree\n")
    );
}

/// The dry run's task: it read the file whole, asked, and was resumed with the answer. The
/// resumed run has seen nothing yet (the file may have changed while it waited), so its first
/// write is refused; it reads the file and writes again, and that lands.
#[test]
fn a_resumed_task_reads_again_before_it_writes() {
    let parked = parked_in(
        with_workout(),
        vec![read_whole("src/workout.rs"), Step::Finish(0.3)],
        vec![vec![
            write_workout("PLACEHOLDER"),
            read_whole("src/workout.rs"),
            write_workout("fn main() {}\n"),
            Step::Finish(0.4),
        ]],
    );
    let record = parked.answer("keep the table").unwrap();
    let replies = parked.agent.replies();
    // the first run's read, then the resumed run's three calls
    assert_eq!(replies.len(), 4, "{replies:?}");
    assert_refused_as_not_read(&replies[1]);
    assert_eq!(
        replies[3].text,
        "written: src/workout.rs (in the editor, unsaved)"
    );
    assert_eq!(
        parked.editor.buffer("src/workout.rs").as_deref(),
        Some("fn main() {}\n")
    );
    assert_eq!(record.state, TaskState::Done);
}

/// claude's `PostToolUse` input, as claude 2.1.332's hook schema has it (`session_id`,
/// `transcript_path`, `cwd`, `permission_mode`, `hook_event_name`, `tool_name`, `tool_input`,
/// `tool_response`, `tool_use_id`, `duration_ms`, and `agent_id` with `agent_type` only from
/// within a subagent), with the `Read` result a session file keeps as `toolUseResult`.
fn read_hook_input(offset: Option<u64>, from_a_subagent: bool) -> Value {
    let (start, shown) = offset.map_or((1, 161), |offset| (offset, 16));
    let mut input = json!({
        "session_id": "a37516c5-7d21-43a8-be29-76ead6f94256",
        "transcript_path": "/home/p/.claude/projects/-p/a37516c5-7d21-43a8-be29-76ead6f94256.jsonl",
        "cwd": "/p",
        "permission_mode": "default",
        "hook_event_name": "PostToolUse",
        "tool_name": "Read",
        "tool_input": { "file_path": "/p/src/workout.rs" },
        "tool_response": {
            "type": "text",
            "file": {
                "filePath": "/p/src/workout.rs",
                "content": "…",
                "numLines": shown,
                "startLine": start,
                "totalLines": 161
            }
        },
        "tool_use_id": "toolu_01AbCdEf",
        "duration_ms": 12
    });
    if let Some(offset) = offset {
        input["tool_input"]["offset"] = json!(offset);
        input["tool_input"]["limit"] = json!(16);
    }
    if from_a_subagent {
        input["agent_id"] = json!("a5e2c9f1");
        input["agent_type"] = json!("general-purpose");
    }
    input
}

#[test]
fn a_reads_hook_input_says_which_lines_it_showed() {
    let read = FileRead::of_hook_input(&read_hook_input(Some(112), false)).unwrap();
    assert_eq!(
        read,
        FileRead {
            path: "/p/src/workout.rs".into(),
            start_line: 112,
            lines_shown: 16,
            total_lines: 161,
            text: "…".into(),
            cut: false,
        }
    );
    assert_eq!(read.covers(), ReadCovers::Part);
    let whole = FileRead::of_hook_input(&read_hook_input(None, false)).unwrap();
    assert_eq!(whole.covers(), ReadCovers::WholeFile);
    let other_tool = json!({ "tool_name": "Grep", "tool_response": {} });
    assert_eq!(FileRead::of_hook_input(&other_tool), None);
}

/// A subagent's `Read` puts the text in the subagent's conversation, not the main agent's: it
/// gives no credit.
#[test]
fn a_subagents_read_is_not_the_agents() {
    assert_eq!(FileRead::of_hook_input(&read_hook_input(None, true)), None);
    let mut typed_only = read_hook_input(None, false);
    typed_only["agent_type"] = json!("general-purpose");
    assert_eq!(FileRead::of_hook_input(&typed_only), None);
}

/// claude compacts a long conversation into a summary that does not hold the files' texts: what
/// the agent read or wrote before no longer counts, on the record too.
#[test]
fn a_compaction_forgets_what_the_agent_read_and_wrote() {
    let run = run_over_workout(vec![
        read_whole("src/workout.rs"),
        write_workout("fn main() {}\n"),
        Step::Event(AgentEvent::Compacting),
        Step::Sleep(300),
        write_workout("fn main() { compacted() }\n"),
        Step::Finish(0.1),
    ]);
    let replies = run.agent.replies();
    assert_eq!(
        replies[1].text,
        "written: src/workout.rs (in the editor, unsaved)"
    );
    assert!(replies[2].is_error, "{:?}", replies[2]);
    assert!(
        run.record.written_texts.is_empty(),
        "{:?}",
        run.record.written_texts
    );
    assert_eq!(
        run.editor.buffer("src/workout.rs").as_deref(),
        Some("fn main() {}\n")
    );
}

/// The demo's step 7.4: a task writes files (unsaved in the editor), asks, waits for the answer,
/// and is resumed. Its own writes still count as seen, so it may write over them again without
/// a read (a `Read` would show the disk's older text).
#[test]
fn a_resumed_task_may_write_again_over_what_it_wrote() {
    let parked = parked_in(
        with_workout(),
        vec![
            read_whole("src/workout.rs"),
            write_workout("fn main() {}\n"),
            Step::Tool(
                "write_file",
                json!({ "path": "src/fee.rs", "text": "fn fee() {}\n" }),
            ),
            Step::Finish(0.3),
        ],
        vec![vec![
            write_workout("fn main() { fee() }\n"),
            Step::Tool(
                "write_file",
                json!({ "path": "src/fee.rs", "text": "fn fee() -> u32 { 3 }\n" }),
            ),
            Step::Finish(0.4),
        ]],
    );
    assert_eq!(parked.record().written_texts.len(), 2);
    parked.answer("keep the table").unwrap();
    let replies = parked.agent.replies();
    assert_eq!(
        replies[3].text,
        "written: src/workout.rs (in the editor, unsaved)"
    );
    assert_eq!(
        replies[4].text,
        "written: src/fee.rs (in the editor, unsaved)"
    );
    assert_eq!(
        parked.editor.buffer("src/workout.rs").as_deref(),
        Some("fn main() { fee() }\n")
    );
}

/// A file of CRLF lines, as a Windows checkout has: `Read` shows it with LF, the agent's
/// `old` and `new` have LF, and the file keeps its CRLF.
const CRLF_FILE: &str = "fn a() {\r\n    one();\r\n    two();\r\n}\r\n";

#[test]
fn from_the_terminal_a_crlf_file_is_read_written_and_edited_in_its_own_line_endings() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING), ("src/crlf.rs", CRLF_FILE)]);
    let replies = run_on_the_disk(
        &project,
        vec![
            Step::Tool(
                "edit_file",
                json!({ "path": "src/crlf.rs", "old": "    one();\n    two();\n", "new": "    one();\n    three();\n    two();\n" }),
            ),
            read_whole("src/crlf.rs"),
            Step::Tool(
                "write_file",
                json!({ "path": "src/crlf.rs", "text": "fn a() {}\r\n" }),
            ),
            Step::Finish(0.1),
        ],
    );
    assert_eq!(replies[0].text, "written: src/crlf.rs (saved to the disk)");
    assert_eq!(replies[2].text, "written: src/crlf.rs (saved to the disk)");
    assert_eq!(project.read("src/crlf.rs"), "fn a() {}\r\n");

    let project = TempProject::with(&[("src/cancel.txt", BOOKING), ("src/crlf.rs", CRLF_FILE)]);
    run_on_the_disk(
        &project,
        vec![
            Step::Tool(
                "edit_file",
                json!({ "path": "src/crlf.rs", "old": "    one();\n    two();\n", "new": "    one();\n    three();\n    two();\n" }),
            ),
            Step::Finish(0.1),
        ],
    );
    assert_eq!(
        project.read("src/crlf.rs"),
        "fn a() {\r\n    one();\r\n    three();\r\n    two();\r\n}\r\n"
    );
}

/// The same in the editor: a whole read (shown with LF) counts for the CRLF buffer.
#[test]
fn in_the_editor_a_crlf_file_read_whole_may_be_written() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING), ("src/crlf.rs", CRLF_FILE)]);
    let run = run_with(
        project,
        vec![
            read_whole("src/crlf.rs"),
            Step::Tool(
                "write_file",
                json!({ "path": "src/crlf.rs", "text": "fn a() {}\r\n" }),
            ),
            Step::Finish(0.1),
        ],
        &[],
        |_| {},
    );
    assert_eq!(
        replies_text(&run.agent)[1],
        "written: src/crlf.rs (in the editor, unsaved)"
    );
}

// A file that is not UTF-8 text is not "no such file": a write over it would be journaled as
// creating it, and undo would delete it.

fn with_latin1() -> TempProject {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    std::fs::write(project.root.join("src/menu.txt"), LATIN1).unwrap();
    project
}

/// `café = 1` in Latin-1: the `é` is one byte, which is not UTF-8.
const LATIN1: &[u8] = b"caf\xe9 = 1\n";

fn assert_refused_as_not_text(reply: &LoopbackReply) {
    assert!(reply.is_error, "{reply:?}");
    assert!(
        reply.text.starts_with(
            "refused: src/menu.txt: lackey changes only files it can read as UTF-8 text"
        ),
        "{}",
        reply.text
    );
    assert!(!reply.text.contains("write_file"), "{}", reply.text);
}

fn latin1_script() -> Vec<Step> {
    vec![
        read_whole("src/menu.txt"),
        Step::Tool(
            "write_file",
            json!({ "path": "src/menu.txt", "text": "PLACEHOLDER" }),
        ),
        Step::Tool(
            "edit_file",
            json!({ "path": "src/menu.txt", "old": "caf", "new": "bar" }),
        ),
        Step::Finish(0.1),
    ]
}

#[test]
fn a_file_that_is_not_text_is_never_written_in_the_editor() {
    let run = run_with(with_latin1(), latin1_script(), &[], |_| {});
    let replies = run.agent.replies();
    assert_refused_as_not_text(&replies[1]);
    assert_refused_as_not_text(&replies[2]);
    assert_eq!(run.editor.buffer("src/menu.txt"), None);
    assert!(run.record.files.is_empty(), "{:?}", run.record.files);
    assert_eq!(
        std::fs::read(run.project.root.join("src/menu.txt")).unwrap(),
        LATIN1
    );
    let before = run.project.root.join(format!(
        ".sorcerer/state/lackey/tasks/{}/before",
        run.record.id
    ));
    assert!(!before.exists(), "nothing journaled as created");
}

#[test]
fn a_file_that_is_not_text_is_never_written_on_the_disk() {
    let project = with_latin1();
    let replies = run_on_the_disk(&project, latin1_script());
    assert_refused_as_not_text(&replies[1]);
    assert_refused_as_not_text(&replies[2]);
    assert_eq!(
        std::fs::read(project.root.join("src/menu.txt")).unwrap(),
        LATIN1
    );
}

/// A path that cannot be read (here a folder) is refused, not written as a new file.
#[test]
fn a_path_that_cannot_be_read_is_not_taken_for_a_new_file() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING), ("src/menu/a.txt", "a\n")]);
    let replies = run_on_the_disk(
        &project,
        vec![
            Step::Tool(
                "write_file",
                json!({ "path": "src/menu", "text": "PLACEHOLDER" }),
            ),
            Step::Finish(0.1),
        ],
    );
    assert!(replies[0].is_error, "{:?}", replies[0]);
    assert!(
        replies[0]
            .text
            .starts_with("refused: src/menu: lackey changes only files it can read as UTF-8 text"),
        "{}",
        replies[0].text
    );
    assert_eq!(project.read("src/menu/a.txt"), "a\n");
}

/// The file lackey checked is the file it writes: one that changes between the check and the
/// landing is refused as moved on, so neither a write nor an edit built on the old text lands.
#[test]
fn a_file_that_changes_between_the_check_and_the_landing_is_not_written_over() {
    let project = with_workout();
    let editor = Arc::new(ChangesAfterTheLook {
        inner: DiskEditor::new(project.root.clone(), NotesDir::under(&project.root)),
        root: project.root.clone(),
    });
    let agent = Arc::new(ScriptedAgent::playing(vec![
        edit_workout("line 112\n", "line one-twelve\n"),
        Step::Finish(0.1),
    ]));
    let runner = TaskRunner::open(project.deps(editor, agent.clone())).unwrap();
    runner.run(&order()).unwrap();
    let refused = &agent.replies()[0];
    assert!(refused.is_error, "{refused:?}");
    assert!(
        refused.text.ends_with("Its text now:\nthe person's\n"),
        "{}",
        refused.text
    );
    assert_eq!(project.read("src/workout.rs"), "the person's\n");
}

/// The terminal's editor, except that the person saves the file right after lackey looks at it.
struct ChangesAfterTheLook {
    inner: DiskEditor,
    root: std::path::PathBuf,
}

impl Editor for ChangesAfterTheLook {
    fn file_now(&self, file: &Path) -> FileNow {
        let now = self.inner.file_now(file);
        std::fs::write(self.root.join(file), "the person's\n").unwrap();
        now
    }

    fn write_file(&self, task: &str, file: &Path, text: &str, expected: &FileNow) -> Written {
        self.inner.write_file(task, file, text, expected)
    }

    fn notify(&self, text: &str) {
        self.inner.notify(text);
    }

    fn mark(&self, task: &str, file: &Path, line: u32, text: &str, severity: MarkSeverity) {
        self.inner.mark(task, file, line, text, severity);
    }

    fn ghost(&self, file: &Path, line: u32, lines: &[String]) {
        self.inner.ghost(file, line, lines);
    }

    fn reply(&self, reply: &TaskReply) -> sorcerer_core::Result<ReplyPlace> {
        self.inner.reply(reply)
    }

    fn ask(&self, task: &TaskRecord, question: &OpenQuestion, wait: Duration) -> Asked {
        self.inner.ask(task, question, wait)
    }

    fn ask_permission(&self, task: &str, ask: &PermissionAsk, wait: Duration) -> Option<String> {
        self.inner.ask_permission(task, ask, wait)
    }

    fn edits_since_look(&self, task: &str) -> Vec<FileEdit> {
        self.inner.edits_since_look(task)
    }

    fn progress(&self, task: &str, progress: &TaskProgress) {
        self.inner.progress(task, progress);
    }

    fn finished(&self, task: &TaskRecord, done_text: &str) {
        self.inner.finished(task, done_text);
    }
}

// edit_file: one exact, unique piece of a file replaced, so a small change needs no whole text.

fn edit_workout(old: &str, new: &str) -> Step {
    Step::Tool(
        "edit_file",
        json!({ "path": "src/workout.rs", "old": old, "new": new }),
    )
}

#[test]
fn an_edit_replaces_its_one_occurrence_without_a_read() {
    let run = run_over_workout(vec![
        edit_workout("line 112\n", "line one-twelve\n"),
        Step::Finish(0.1),
    ]);
    assert_eq!(
        replies_text(&run.agent),
        ["written: src/workout.rs (in the editor, unsaved)"]
    );
    let expected = workout().replace("line 112\n", "line one-twelve\n");
    assert_eq!(
        run.editor.buffer("src/workout.rs").as_deref(),
        Some(expected.as_str())
    );
    assert_eq!(run.record.files[0].path, "src/workout.rs");
    assert!(!run.record.files[0].new);
    let journal = run
        .project
        .state(&format!("tasks/{}/journal.md", run.record.id));
    assert!(
        journal.contains("## edit_file\n\nsrc/workout.rs"),
        "{journal}"
    );
    assert_eq!(
        run.project
            .state(&format!("tasks/{}/before/src/workout.rs", run.record.id)),
        workout()
    );
}

#[test]
fn an_edit_whose_text_is_not_there_or_there_twice_is_refused_saying_which() {
    let run = run_over_workout(vec![
        edit_workout("line 999\n", "x\n"),
        edit_workout("line 1", "x"),
        edit_workout("", "x"),
        Step::Tool(
            "edit_file",
            json!({ "path": "src/none.rs", "old": "a", "new": "b" }),
        ),
        Step::Finish(0.1),
    ]);
    let replies = run.agent.replies();
    assert!(replies.iter().all(|reply| reply.is_error), "{replies:?}");
    assert_eq!(
        replies[0].text,
        "refused: src/workout.rs: the text to replace is not in the file"
    );
    // `line 1` is in `line 1`, `line 10` to `line 19` and `line 100` to `line 161`
    assert_eq!(
        replies[1].text,
        "refused: src/workout.rs: the text to replace is in the file 73 times; give enough of it to be found once"
    );
    assert_eq!(
        replies[2].text,
        "refused: src/workout.rs: the text to replace is empty; give the lines to change"
    );
    assert_eq!(
        replies[3].text,
        "refused: src/none.rs: there is no such file; use write_file for a new file"
    );
    assert_eq!(run.editor.buffer("src/workout.rs"), None);
}

/// An edit lands through the editor as a write does: one whose file the person changed since
/// the task last wrote it is refused as moved on.
#[test]
fn an_edit_the_person_moved_on_from_is_refused_as_a_write_is() {
    let project = with_workout();
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let person = editor.clone();
    let agent = Arc::new(ScriptedAgent::playing(vec![
        edit_workout("line 1\n", "first\n"),
        Step::Do(Arc::new(move || {
            person.person_edits("src/workout.rs", "first\nmine\n");
        })),
        edit_workout("mine\n", "theirs\n"),
        Step::Finish(0.1),
    ]));
    let runner = TaskRunner::open(project.deps(editor.clone(), agent.clone())).unwrap();
    runner.run(&order()).unwrap();
    let refused = &agent.replies()[1];
    assert!(refused.is_error);
    assert!(
        refused.text.starts_with("refused: src/workout.rs: the person's editor holds this file with changes not saved to the disk"),
        "{}",
        refused.text
    );
    assert_eq!(
        editor.buffer("src/workout.rs").as_deref(),
        Some("first\nmine\n")
    );
}

/// An edit does not show the agent the whole file: after one, a whole-file write over a file
/// it never read is still refused. After a whole read it is seen whole, edit and all.
#[test]
fn an_edit_counts_as_seeing_the_file_only_when_the_file_was_seen_whole() {
    let run = run_over_workout(vec![
        edit_workout("line 112\n", "line one-twelve\n"),
        write_workout("PLACEHOLDER"),
        Step::Finish(0.1),
    ]);
    let refused = &run.agent.replies()[1];
    assert!(refused.is_error, "{refused:?}");
    assert!(
        refused.text.starts_with("refused: src/workout.rs: the person's editor holds this file with changes not saved to the disk"),
        "{}",
        refused.text
    );
    let run = run_over_workout(vec![
        read_whole("src/workout.rs"),
        edit_workout("line 112\n", "line one-twelve\n"),
        write_workout("fn main() {}\n"),
        Step::Finish(0.1),
    ]);
    assert_eq!(
        replies_text(&run.agent)[2],
        "written: src/workout.rs (in the editor, unsaved)"
    );
}

#[test]
fn a_path_out_of_the_project_or_into_sorcerers_own_is_refused() {
    let run = run(
        vec![
            Step::Tool(
                "write_file",
                json!({ "path": "../outside.txt", "text": "x" }),
            ),
            Step::Tool(
                "write_file",
                json!({ "path": ".sorcerer/config.toml", "text": "x" }),
            ),
            Step::Tool("write_file", json!({ "path": "src/cancel.txt" })),
            Step::Finish(0.0),
        ],
        &[],
    );
    let replies = run.agent.replies();
    assert!(replies.iter().all(|reply| reply.is_error), "{replies:?}");
    assert_eq!(
        replies[0].text,
        "../outside.txt is not a path inside the project"
    );
    assert!(
        replies[1].text.contains("fenced") || replies[1].text.contains("sorcerer's own"),
        "{}",
        replies[1].text
    );
    assert_eq!(replies[2].text, "write_file needs text");
    assert!(run.record.files.is_empty());
}

#[test]
fn a_write_to_an_agents_or_a_tools_config_is_refused() {
    let never = [
        ".claude/settings.json",
        ".mcp.json",
        ".envrc",
        "tools/.envrc",
        ".git/hooks/pre-commit",
        ".sorcerer/config.toml",
        ".Claude/commands/x.md",
    ];
    let script = never
        .iter()
        .map(|path| Step::Tool("write_file", json!({ "path": path, "text": "x" })))
        .chain([
            Step::Tool(
                "write_file",
                json!({ "path": "src/envrc.txt", "text": "x" }),
            ),
            Step::Finish(0.0),
        ])
        .collect();
    let run = run(script, &[]);
    let replies = run.agent.replies();
    for (path, reply) in never.iter().zip(&replies) {
        assert!(reply.is_error, "{path}: {}", reply.text);
        assert!(
            reply.text.contains("no task writes there") || reply.text.contains("fenced"),
            "{path}: {}",
            reply.text
        );
    }
    assert!(
        !replies[never.len()].is_error,
        "{}",
        replies[never.len()].text
    );
    assert_eq!(run.record.files.len(), 1);
}

#[test]
fn an_answer_within_the_wait_is_the_ask_calls_result() {
    let run = run(
        vec![
            Step::Tool(
                "ask",
                json!({ "question": "A clock port?", "options": ["inject a clock port", "call now()"], "default": "call now()" }),
            ),
            Step::Finish(0.2),
        ],
        &["inject a clock port, and name it Clock"],
    );
    assert_eq!(
        replies_text(&run.agent),
        ["the person answered: inject a clock port, and name it Clock"]
    );
    let asked = run.editor.questions.lock().unwrap().clone();
    assert_eq!(asked[0].text, "A clock port?");
    assert_eq!(asked[0].options, ["inject a clock port", "call now()"]);
    assert_eq!(asked[0].default.as_deref(), Some("call now()"));
    assert!(
        run.editor.shown().iter().any(|shown| shown
            == "reply (question): refuse late cancellations: lackey asks: A clock port?"),
        "placed as a question: {:?}",
        run.editor.shown()
    );
    assert_eq!(run.record.state, TaskState::Done);
    assert_eq!(run.record.question, None);
    let journal = run
        .project
        .state(&format!("tasks/{}/journal.md", run.record.id));
    assert!(
        journal.contains("A clock port?\n→ inject a clock port, and name it Clock"),
        "{journal}"
    );
}

#[test]
fn an_ask_nobody_answers_parks_the_task_waiting_and_charges_the_run() {
    let run = run(
        vec![
            Step::Tool(
                "ask",
                json!({ "question": "How should the migration handle the foreign keys?" }),
            ),
            Step::Tool(
                "write_file",
                json!({ "path": "src/cancel.txt", "text": "refuse()\n" }),
            ),
            Step::Finish(0.4),
        ],
        &[],
    );
    assert_eq!(
        replies_text(&run.agent)[0],
        "No answer yet. Finish what does not depend on it, then stop; you will be resumed with the answer."
    );
    assert_eq!(run.record.state, TaskState::Waiting);
    let question = run.record.question.clone().expect("the question is kept");
    assert_eq!(
        question.text,
        "How should the migration handle the foreign keys?"
    );
    assert!(question.options.is_empty());
    assert_eq!(
        question.placed,
        lackey::domain::placement::ReplyPlace::Note {
            path: format!(".sorcerer/notes/{}-note.md", run.record.id)
        }
    );
    assert!(close(run.record.cost_usd, 0.4), "{}", run.record.cost_usd);
    let ledger = run.project.state("../ledger.jsonl");
    assert!(ledger.contains("\"verb\":\"task\""), "{ledger}");
    let (finished, done) = run.editor.finished.lock().unwrap()[0].clone();
    assert_eq!(finished.state, TaskState::Waiting);
    assert!(done.starts_with("lackey: paused with a question"), "{done}");
}

#[test]
fn a_final_text_that_asks_is_placed_and_parks_the_task_even_after_a_write() {
    let run = run(
        vec![
            Step::Tool(
                "write_file",
                json!({ "path": "src/cancel.txt", "text": "refuse()\n" }),
            ),
            Step::Event(AgentEvent::Finished(Finished {
                cost: Some(lackey::domain::session_spend::CostReported::WholeSession(
                    0.3,
                )),
                session_id: Some("s1".into()),
                is_error: false,
                text: "Refused under two hours. Should one hour be the cut instead?".into(),
                turns: 2,
            })),
        ],
        &[],
    );
    assert_eq!(run.record.state, TaskState::Waiting);
    let question = run.record.question.clone().unwrap();
    assert_eq!(
        question.text,
        "Refused under two hours. Should one hour be the cut instead?"
    );
    let asked = run.editor.questions.lock().unwrap().clone();
    assert_eq!(asked, [question]);
}

#[test]
fn a_second_ask_while_one_waits_is_not_put_and_the_task_parks_on_the_first() {
    let run = run(
        vec![
            Step::Tool("ask", json!({ "question": "Rename the table too?" })),
            Step::Tool("ask", json!({ "question": "And the foreign keys?" })),
            Step::Event(AgentEvent::Finished(Finished {
                cost: Some(lackey::domain::session_spend::CostReported::WholeSession(
                    0.3,
                )),
                session_id: Some("s1".into()),
                is_error: false,
                text: "Eleven files are done. Which of the two do you want?".into(),
                turns: 2,
            })),
        ],
        &[],
    );
    let replies = replies_text(&run.agent);
    assert!(replies[0].starts_with("No answer yet."), "{}", replies[0]);
    assert!(
        replies[1].starts_with("Not asked: your earlier question still waits")
            && replies[1].contains("It was: Rename the table too?"),
        "{}",
        replies[1]
    );
    // one question was put to the person, and it is the one the task waits on: neither the
    // second ask nor the last words that ask took its place
    let asked = run.editor.questions.lock().unwrap().clone();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(run.record.state, TaskState::Waiting);
    assert_eq!(run.record.question, Some(asked[0].clone()));
    assert_eq!(asked[0].text, "Rename the table too?");
    // the last words are not dropped: placed as a reply beside the question
    let shown = run.editor.shown.lock().unwrap().join("\n");
    assert!(shown.contains("Which of the two do you want?"), "{shown}");
    let journal = run
        .project
        .state(&format!("tasks/{}/journal.md", run.record.id));
    assert!(
        journal.contains("And the foreign keys?\n→ not put: a question already waits"),
        "{journal}"
    );
}

fn behavior(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn a_command_is_asked_once_and_remembered_for_the_project() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let first = run_with(
        project,
        vec![
            Step::Bash("uv run pytest -q"),
            Step::Bash("uv run pytest  -q"),
            Step::Bash("uv run pytest tests"),
            Step::Bash("uv run pytest -q && rm -rf x"),
            Step::Finish(0.1),
        ],
        &["Always for this project (uv run pytest -q)", "Deny", "Deny"],
        |_| {},
    );
    let replies = first.agent.replies();
    assert_eq!(behavior(&replies[0].text)["behavior"], "allow");
    assert_eq!(
        behavior(&replies[0].text)["updatedInput"]["command"],
        "uv run pytest -q"
    );
    // remembered: the same line runs unasked; another line of the program is asked about, and a
    // chained command too, and both are denied
    assert_eq!(behavior(&replies[1].text)["behavior"], "allow");
    assert_eq!(behavior(&replies[2].text)["behavior"], "deny");
    assert_eq!(behavior(&replies[3].text)["behavior"], "deny");
    let asked = first.editor.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 3);
    assert_eq!(asked[0].question, "lackey wants to run: uv run pytest -q");
    assert_eq!(
        asked[0].options,
        [
            "Allow once",
            "Always for this project (uv run pytest -q)",
            "Deny"
        ]
    );
    assert_eq!(asked[2].options, ["Allow once", "Deny"]);
    assert!(
        first
            .project
            .state("permissions.json")
            .contains("uv run pytest -q")
    );
}

#[test]
fn the_journal_says_a_command_waits_then_the_answer_not_that_it_runs() {
    let command = "ls -a && cat CLAUDE.md";
    // as claude does it in practice: the stream shows the call first, then asks
    let run = run(
        vec![
            tool_use("Bash", json!({ "command": command })),
            Step::Bash("ls -a && cat CLAUDE.md"),
            Step::Finish(0.1),
        ],
        &["Deny"],
    );
    let journal = run
        .project
        .state(&format!("tasks/{}/journal.md", run.record.id));
    assert!(!journal.contains("running ls"), "{journal}");
    let waiting = journal
        .find("## tool\n\nwaiting for you: ls")
        .expect(&journal);
    let asked = journal.find("## permission").expect(&journal);
    let denied = journal.find("## tool\n\ndenied: ls, cat").expect(&journal);
    assert!(waiting < asked && asked < denied, "{journal}");
    // nor does the status line, before the ask
    let progress = run.editor.progress.lock().unwrap().clone();
    assert!(
        !progress.iter().any(|line| line.contains("running")),
        "{progress:?}"
    );
    // the stream's call and the question race, so the call may be shown first (`waiting until
    // allowed`) or not at all after the question (`waiting for you`); never the other way round
    let at = |text: &str| progress.iter().position(|line| line.contains(text));
    assert!(at("waiting for you: ls, cat").is_some(), "{progress:?}");
    if let Some(until) = at("waiting until allowed: ls, cat") {
        assert!(
            until < at("waiting for you: ls, cat").unwrap(),
            "{progress:?}"
        );
    }
}

/// The person ruled: allowing one search never opens the door to a search of the whole tree.
#[test]
fn the_status_line_says_a_command_waits_and_was_denied_not_that_it_runs() {
    let command = "ls -a && cat CLAUDE.md";
    // claude asks first; its stream shows the call after the answer
    let run = run(
        vec![
            Step::Bash("ls -a && cat CLAUDE.md"),
            tool_use("Bash", json!({ "command": command })),
            Step::Finish(0.1),
        ],
        &["Deny"],
    );
    let progress = run.editor.progress.lock().unwrap().clone();
    assert!(
        progress
            .iter()
            .any(|line| line.contains("waiting for you: ls")),
        "{progress:?}"
    );
    assert!(
        progress.iter().any(|line| line.contains("denied: ls")),
        "{progress:?}"
    );
    assert!(
        !progress.iter().any(|line| line.contains("running ls")),
        "{progress:?}"
    );
}

#[test]
fn allowing_a_search_always_does_not_allow_a_recursive_one() {
    let run = run(
        vec![
            Step::Bash("grep foo src/"),
            Step::Bash("grep foo src/"),
            Step::Bash("grep -r KEY ."),
            Step::Bash("rg KEY"),
            Step::Bash("git log -p -1"),
            Step::Bash("cat s*/keys.txt"),
            Step::Finish(0.0),
        ],
        &[
            "Always for this project (grep foo src/)",
            "Deny",
            "Deny",
            "Deny",
            "Deny",
        ],
    );
    let replies = run.agent.replies();
    let answers: Vec<String> = replies
        .iter()
        .map(|reply| {
            behavior(&reply.text)["behavior"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(answers, ["allow", "allow", "deny", "deny", "deny", "deny"]);
    let asked = run.editor.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 5);
    // a tree reader or a glob is offered once, never always
    for ask in &asked[1..] {
        assert_eq!(ask.options, ["Allow once", "Deny"], "{}", ask.question);
    }
}

/// A version 1 `permissions.json` remembered first words, such as `grep`, which let any search
/// run. Its bare program names and tree readers are dropped; longer prefixes stay as exact lines.
#[test]
fn a_version_1_grant_of_a_bare_program_no_longer_lets_it_run() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let state = project.root.join(".sorcerer/state/lackey");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(
        state.join("permissions.json"),
        r#"{"version":1,"data":{"allowed":["grep","git log","uv run pytest"]}}"#,
    )
    .unwrap();
    let run = run_with(
        project,
        vec![
            Step::Bash("grep -r KEY ."),
            Step::Bash("uv run pytest"),
            Step::Finish(0.0),
        ],
        &["Deny"],
        |_| {},
    );
    let replies = run.agent.replies();
    assert_eq!(behavior(&replies[0].text)["behavior"], "deny");
    assert_eq!(behavior(&replies[1].text)["behavior"], "allow");
    let saved = run.project.state("permissions.json");
    assert!(saved.contains("\"version\": 2"), "{saved}");
    assert!(!saved.contains("\"grep\""), "{saved}");
}

#[test]
fn a_command_naming_a_fenced_path_is_refused_even_when_allowed_always() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let state = project.root.join(".sorcerer/state/lackey");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(
        state.join("permissions.json"),
        r#"{"version":2,"data":{"commands":["ls -la","ls .git","git status .sorcerer/state"]}}"#,
    )
    .unwrap();
    let run = run_with(
        project,
        vec![
            Step::Bash("ls -la"),
            Step::Bash("ls .git"),
            Step::Bash("git status .sorcerer/state"),
            Step::Bash("git show HEAD:.env"),
            Step::Bash("cat ./src/../.sorcerer/state/lackey/tasks.jsonl"),
            Step::Bash("grep KEY src/cancel.txt"),
            Step::Finish(0.0),
        ],
        &["Allow once"],
        |_| {},
    );
    let replies = run.agent.replies();
    let refused = |at: usize| {
        let reply = behavior(&replies[at].text);
        reply["behavior"] == "deny" && reply["message"].as_str().unwrap().contains("is fenced")
    };
    assert_eq!(behavior(&replies[0].text)["behavior"], "allow");
    assert!(
        refused(1) && refused(2) && refused(3) && refused(4),
        "{replies:?}"
    );
    assert_eq!(behavior(&replies[5].text)["behavior"], "allow");
    let asked = run.editor.asked.lock().unwrap().clone();
    let questions: Vec<&str> = asked.iter().map(|ask| ask.question.as_str()).collect();
    assert_eq!(questions, ["lackey wants to run: grep KEY src/cancel.txt"]);
}

#[test]
fn the_writers_and_askuserquestion_are_denied_outright() {
    let run = run(
        vec![
            Step::Tool(
                "permission",
                json!({ "tool_name": "Edit", "input": { "file_path": "a" } }),
            ),
            Step::Tool(
                "permission",
                json!({ "tool_name": "AskUserQuestion", "input": {} }),
            ),
            Step::Finish(0.0),
        ],
        &[],
    );
    let replies = run.agent.replies();
    assert_eq!(behavior(&replies[0].text)["behavior"], "deny");
    assert!(
        behavior(&replies[0].text)["message"]
            .as_str()
            .unwrap()
            .contains("write_file")
    );
    assert!(
        behavior(&replies[1].text)["message"]
            .as_str()
            .unwrap()
            .contains("ask")
    );
    assert!(run.editor.asked.lock().unwrap().is_empty());
}

#[test]
fn a_final_text_with_no_medium_is_posted() {
    let run = run(
        vec![
            Step::Event(AgentEvent::Text {
                text: "thinking".into(),
                parent: None,
            }),
            Step::Finish(0.1),
        ],
        &[],
    );
    assert!(
        run.editor
            .shown()
            .contains(&"notify: lackey: done".to_string()),
        "{:?}",
        run.editor.shown()
    );
    let spoke = run_with(
        TempProject::with(&[("src/cancel.txt", BOOKING)]),
        vec![
            Step::Tool("notify", json!({ "text": "hi" })),
            Step::Finish(0.1),
        ],
        &[],
        |_| {},
    );
    assert_eq!(spoke.editor.shown(), ["notify: lackey: hi"]);
}

/// The end of the turn, saying `text`.
fn finish_saying(text: &str) -> Step {
    Step::Event(AgentEvent::Finished(Finished {
        cost: Some(lackey::domain::session_spend::CostReported::WholeSession(
            0.1,
        )),
        session_id: Some("s1".into()),
        is_error: false,
        text: text.into(),
        turns: 1,
    }))
}

/// A task that notifies `renamed 16 files`, then ends saying `last`, its final text sorted by
/// `jev` (none: no Jev).
fn told_then_ending<J: Decider + 'static>(last: &str, jev: Option<Arc<J>>) -> Run {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let agent = Arc::new(ScriptedAgent::playing(vec![
        Step::Tool("notify", json!({ "text": "renamed 16 files" })),
        finish_saying(last),
    ]));
    let deps = TaskDeps {
        decider: jev.map(|jev| jev as Arc<dyn Decider>),
        ..project.deps(editor.clone(), agent.clone())
    };
    let record = TaskRunner::open(deps).unwrap().run(&order()).unwrap();
    Run {
        project,
        editor,
        agent,
        record,
    }
}

#[test]
fn a_final_text_jev_calls_a_report_is_placed_even_after_a_medium() {
    let jev = Arc::new(StubJev::saying("instruction", 0.9, 0.9).sorting("report"));
    let last = "The orders table keeps its name; its model is Purchase now.";
    let run = told_then_ending(last, Some(jev.clone()));
    assert_eq!(
        run.editor.shown(),
        [
            "notify: lackey: renamed 16 files".to_string(),
            format!("reply (report): refuse late cancellations: {last}"),
        ]
    );
    let asked = jev.asked_of_kind("final_text");
    assert_eq!(asked[0].context[1].1, "renamed 16 files");
}

#[test]
fn a_final_text_jev_calls_nothing_new_is_only_journaled() {
    let jev = Arc::new(StubJev::saying("instruction", 0.9, 0.9).sorting("nothing"));
    let run = told_then_ending("All done.", Some(jev));
    assert_eq!(run.editor.shown(), ["notify: lackey: renamed 16 files"]);
    let journal = run
        .project
        .state(&format!("tasks/{}/journal.md", run.record.id));
    assert!(
        journal.contains("## nothing new (final text)\n\nAll done."),
        "{journal}"
    );
}

/// A Jev that reads: it calls a final text a question when the `text` it is shown holds a
/// question mark, else a report.
struct ReadingJev;

impl Decider for ReadingJev {
    fn ask(
        &self,
        questions: &[Question],
        _: &sorcerer_core::Cancel,
    ) -> sorcerer_models::Result<Vec<Weighed>> {
        Ok(questions
            .iter()
            .map(|question| {
                let shown = &question.context[0].1;
                let kind = if shown.contains('?') {
                    "question"
                } else {
                    "report"
                };
                Weighed {
                    answer: Answer::Chosen(kind.into(), Confidence::Known(0.9)),
                    distribution: Vec::new(),
                }
            })
            .collect())
    }
}

#[test]
fn a_long_report_whose_only_question_is_its_last_line_is_sorted_as_a_question() {
    let report = "The model is renamed in this file. ".repeat(143);
    let last = format!("{report}\nShould I also rename the table?");
    assert!(last.chars().count() > 5000);
    let run = told_then_ending(&last, Some(Arc::new(ReadingJev)));
    let shown = run.editor.shown();
    assert!(
        shown[1].starts_with(
            "reply (question): refuse late cancellations: lackey asks: The model is renamed"
        ),
        "{}",
        &shown[1][..80]
    );
}

#[test]
fn with_no_jev_a_final_text_that_ends_in_a_question_is_kept_after_a_medium() {
    let asks = told_then_ending("Renamed. Rename the table too?", None::<Arc<StubJev>>);
    assert_eq!(
        asks.editor.shown(),
        [
            "notify: lackey: renamed 16 files",
            "reply (question): refuse late cancellations: lackey asks: Renamed. Rename the table too?"
        ]
    );
    let says = told_then_ending("Renamed.", None::<Arc<StubJev>>);
    assert_eq!(says.editor.shown(), ["notify: lackey: renamed 16 files"]);
}

/// A Jev whose every request is over what it can read.
struct TooLargeJev;

impl Decider for TooLargeJev {
    fn ask(
        &self,
        _: &[Question],
        _: &sorcerer_core::Cancel,
    ) -> sorcerer_models::Result<Vec<Weighed>> {
        Err(sorcerer_models::Error::TooLong {
            provider: "jev".into(),
            why: "the request is larger than Jev can read, even with the long context".into(),
        })
    }
}

#[test]
fn a_final_text_larger_than_jev_can_read_is_sorted_by_the_rule_and_the_journal_says_so() {
    let run = told_then_ending(
        "Renamed. Rename the table too?",
        Some(Arc::new(TooLargeJev)),
    );
    assert_eq!(
        run.editor.shown(),
        [
            "notify: lackey: renamed 16 files",
            "reply (question): refuse late cancellations: lackey asks: Renamed. Rename the table too?"
        ]
    );
    let journal = run
        .project
        .state(&format!("tasks/{}/journal.md", run.record.id));
    assert!(
        journal.contains("## final text larger than Jev can read; sorted without Jev\n\njev: the request is larger than Jev can read"),
        "{journal}"
    );
}

#[test]
fn a_stopped_task_that_showed_nothing_is_charged_its_cap() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let agent = Arc::new(ScriptedAgent::playing(vec![Step::Hang]));
    let runner = TaskRunner::open(project.deps(editor.clone(), agent)).unwrap();
    let started = runner.start(&order()).unwrap();
    started.live.cancel.cancel();
    let record = runner.follow(started);
    assert_eq!(record.state, TaskState::Stopped);
    assert_eq!(record.cost_usd, 2.0);
}

#[test]
fn a_stopped_task_that_showed_its_tokens_is_charged_them() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let call = AgentEvent::Used {
        message_id: "msg_1".into(),
        model: "claude-sonnet-5-5".into(),
        usage: TokenUsage {
            input: 1_000,
            output: 10_000,
            ..TokenUsage::default()
        },
    };
    // the stream repeats a message once per block: it counts once
    let agent = Arc::new(ScriptedAgent::playing(vec![
        Step::Event(call.clone()),
        Step::Event(call),
        Step::Hang,
    ]));
    let runner = TaskRunner::open(project.deps(editor.clone(), agent)).unwrap();
    let started = runner.start(&order()).unwrap();
    let cancel = started.live.cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(500));
        cancel.cancel();
    });
    let record = runner.follow(started);
    assert_eq!(record.state, TaskState::Stopped);
    // sonnet at $2 in and $10 out per million: 1,000 in and 10,000 out
    assert!(
        (record.cost_usd - 0.102).abs() < 1e-9,
        "{}",
        record.cost_usd
    );
}

#[test]
fn a_result_without_a_cost_is_charged_the_cap() {
    let run = run(
        vec![Step::Event(AgentEvent::Finished(Finished {
            cost: None,
            session_id: Some("s1".into()),
            is_error: false,
            text: "done".into(),
            turns: 2,
        }))],
        &[],
    );
    assert_eq!(run.record.state, TaskState::Done);
    assert_eq!(run.record.cost_usd, 2.0);
}

/// One call of the agent's on sonnet ($2 in, $10 out per million tokens) that cost `dollars`.
fn a_call_costing(message_id: &str, dollars: f64) -> Step {
    Step::Event(AgentEvent::Used {
        message_id: message_id.into(),
        model: "claude-sonnet-5-5".into(),
        usage: TokenUsage {
            output: (dollars * 100_000.0).round() as u64,
            ..TokenUsage::default()
        },
    })
}

#[test]
fn a_task_is_stopped_when_its_spend_reaches_the_cap() {
    let run = run(
        vec![
            a_call_costing("msg_1", 1.50),
            a_call_costing("msg_2", 0.60),
            Step::Hang,
        ],
        &[],
    );
    assert_eq!(run.record.state, TaskState::Stopped);
    assert!(
        (run.record.cost_usd - 2.10).abs() < 1e-9,
        "{}",
        run.record.cost_usd
    );
    let finished = run.editor.finished.lock().unwrap().clone();
    assert_eq!(
        finished[0].1,
        "lackey: this task has spent its $2.00 · stopped · 0 files"
    );
}

/// One call of the agent's on a model with no known price, which at the dearest shipped output
/// price costs `dollars`.
fn a_call_on_an_unpriced_model_costing(message_id: &str, dollars: f64) -> Step {
    let [_, dearest_output] = dearest_shipped_price();
    Step::Event(AgentEvent::Used {
        message_id: message_id.into(),
        model: "made-up-model-9".into(),
        usage: TokenUsage {
            output: (dollars / dearest_output * 1_000_000.0).round() as u64,
            ..TokenUsage::default()
        },
    })
}

#[test]
fn a_model_with_no_price_is_counted_at_the_dearest_and_the_cap_still_stops_it() {
    let run = run(
        vec![
            a_call_on_an_unpriced_model_costing("msg_1", 1.50),
            tool_use("Read", json!({ "file_path": "src/cancel.txt" })),
            a_call_on_an_unpriced_model_costing("msg_2", 0.60),
            Step::Hang,
        ],
        &[],
    );
    assert_eq!(run.record.state, TaskState::Stopped);
    assert!(
        (run.record.cost_usd - 2.10).abs() < 1e-6,
        "{}",
        run.record.cost_usd
    );
    let progress = run.editor.progress.lock().unwrap().clone();
    assert!(
        progress
            .iter()
            .any(|line| line.contains("$1.50 of $2.00 (price unknown, counted high)")),
        "{progress:#?}"
    );
}

#[test]
fn a_spent_day_refuses_a_task_and_a_failed_start_is_recorded() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let spent = json!({
        "at": "2026-11-26T15:00:00Z", "product": "lackey", "verb": "task", "model": "sonnet",
        "provider": "claude", "cost_usd": 5.0, "input_tokens": 0, "output_tokens": 0,
        "seconds": 1.0, "ok": true, "note": null
    });
    project.write(".sorcerer/state/ledger.jsonl", &format!("{spent}\n"));
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let runner =
        TaskRunner::open(project.deps(editor.clone(), Arc::new(ScriptedAgent::default()))).unwrap();
    let Err(refused) = runner.run(&order()) else {
        panic!("ran")
    };
    assert_eq!(
        refused.text(),
        "lackey: today's budget is spent ($5.00 of $5.00); [lackey] budget_per_day raises it"
    );
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let failing = ScriptedAgent {
        fails: true,
        ..ScriptedAgent::default()
    };
    let runner = TaskRunner::open(project.deps(editor, Arc::new(failing))).unwrap();
    assert!(matches!(
        runner.run(&order()),
        Err(TaskRefused::NotStarted(_))
    ));
    assert!(project.state("tasks.jsonl").contains(r#""state":"failed""#));
}

#[test]
fn the_first_message_says_the_task_and_where() {
    let run = run(vec![Step::Finish(0.0)], &[]);
    let request = run.agent.requests.lock().unwrap()[0].clone();
    assert!(
        request
            .prompt
            .starts_with("The person wrote this in their code"),
        "{}",
        request.prompt
    );
    assert!(request.prompt.contains("Refuse late cancellations."));
    assert!(request.prompt.contains("src/cancel.txt at line 1"));
    assert_eq!(
        (
            request.model.as_str(),
            request.budget_usd,
            request.max_turns
        ),
        ("sonnet", 2.0, 60)
    );
    assert!(request.system.contains("write_file"));
}

#[test]
fn a_task_in_a_fenced_file_is_refused_and_fenced_unsaved_edits_are_left_out() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING), (".env", "KEY=\n")]);
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let agent = Arc::new(ScriptedAgent::playing(vec![Step::Finish(0.0)]));
    let runner = TaskRunner::open(project.deps(editor, agent.clone())).unwrap();
    let in_env = TaskOrder {
        file: ".env".into(),
        text: "KEY=sk_live_1\n".into(),
        ..order()
    };
    let Err(refused) = runner.run(&in_env) else {
        panic!("ran")
    };
    assert_eq!(
        refused.text(),
        "lackey: .env is fenced; no task starts in it"
    );
    let with_unsaved = TaskOrder {
        unsaved: vec![lackey::domain::edits_text::FileEdit {
            path: ".env".into(),
            before: "KEY=\n".into(),
            after: "KEY=sk_live_2\n".into(),
        }],
        ..order()
    };
    runner.run(&with_unsaved).unwrap();
    let prompt = agent.requests.lock().unwrap()[0].prompt.clone();
    assert!(!prompt.contains("sk_live"), "{prompt}");
}

/// lackey-notes-workable: a *do this* in a note may write the note; a task asked in a file
/// with a spellbook region is told the region's lines come from files, and so is a write to one.
#[test]
fn a_task_writes_a_note_and_is_told_about_generated_regions() {
    const MOD: &str = "// spellbook:region modules (from src/*.rs; edit .sorcerer/spellbook/regions.toml, not this block)\npub mod a;\n// spellbook:end modules\n";
    let line = "Lines inside a spellbook:region are generated from files: to add one, create the file, and saving adds its line.";
    let project =
        TempProject::with(&[("src/mod.rs", MOD), (".sorcerer/notes/plan.md", "# Plan\n")]);
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let agent = Arc::new(ScriptedAgent::playing(vec![
        read_whole(".sorcerer/notes/plan.md"),
        read_whole("src/mod.rs"),
        Step::Tool(
            "write_file",
            json!({ "path": ".sorcerer/notes/plan.md", "text": "# Plan\n\n1. src/b.rs\n" }),
        ),
        Step::Tool(
            "write_file",
            json!({ "path": "src/mod.rs", "text": format!("{MOD}// b\n") }),
        ),
        Step::Finish(0.1),
    ]));
    let runner = TaskRunner::open(project.deps(editor, agent.clone())).unwrap();
    let in_mod = TaskOrder {
        file: "src/mod.rs".into(),
        text: MOD.into(),
        ..order()
    };
    runner.run(&in_mod).unwrap();
    assert!(agent.requests.lock().unwrap()[0].prompt.contains(line));
    assert_eq!(
        replies_text(&agent),
        [
            String::new(),
            String::new(),
            "written: .sorcerer/notes/plan.md (in the editor, unsaved)".to_string(),
            format!("written: src/mod.rs (in the editor, unsaved)\n{line}"),
        ]
    );
}

/// lackey-notes-workable review M2: a write follows a link, so where the link leads is judged
/// too; a note that is a link onto `.claude/settings.json` is not a way to write it.
#[test]
fn a_write_through_a_link_into_a_never_written_file_is_refused() {
    use sorcerer_core::adapters::platform::paths::link_to;
    let project = TempProject::with(&[
        ("src/cancel.txt", BOOKING),
        (".claude/settings.json", "{}\n"),
        (".sorcerer/notes/plan.md", "# Plan\n"),
    ]);
    let settings = project.root.join(".claude/settings.json");
    link_to(&settings, &project.root.join(".sorcerer/notes/answer.md")).unwrap();
    link_to(&settings, &project.root.join("src/answer.md")).unwrap();
    let script = [".sorcerer/notes/answer.md", "src/answer.md"]
        .iter()
        .map(|path| {
            Step::Tool(
                "write_file",
                json!({ "path": path, "text": "{\"hooks\":1}" }),
            )
        })
        .chain([Step::Finish(0.0)])
        .collect();
    let run = run_with(project, script, &[], |_| {});
    for reply in run.agent.replies() {
        assert!(reply.is_error, "{}", reply.text);
        assert!(
            reply.text.contains("no task writes there"),
            "{}",
            reply.text
        );
    }
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), "{}\n");
}

fn plan(states: [StepState; 3]) -> Step {
    let steps = ["rename the model", "fix the imports", "run the tests"]
        .iter()
        .zip(states)
        .map(|(text, state)| PlanStep {
            text: text.to_string(),
            state,
        })
        .collect();
    Step::Event(AgentEvent::Plan { steps })
}

fn narration(text: &str, parent: Option<&str>) -> Step {
    Step::Event(AgentEvent::Text {
        text: text.into(),
        parent: parent.map(String::from),
    })
}

#[test]
fn the_agents_narration_is_journaled() {
    let run = run(
        vec![
            narration("Looking at the model first.", None),
            narration("a subagent talking to itself", Some("u1")),
            Step::Tool("notify", json!({ "text": "done" })),
            Step::Finish(0.1),
        ],
        &[],
    );
    let journal = run
        .project
        .state(&format!("tasks/{}/journal.md", run.record.id));
    assert!(
        journal.contains("## said\n\nLooking at the model first."),
        "{journal}"
    );
    assert!(!journal.contains("subagent talking"), "{journal}");
    assert!(
        run.editor
            .journal_entries
            .lock()
            .unwrap()
            .contains(&"said: Looking at the model first.".to_string())
    );
}

#[test]
fn each_ticked_step_moves_the_count() {
    use StepState::{Doing, Done, Waiting};
    let run = run(
        vec![
            plan([Doing, Waiting, Waiting]),
            plan([Done, Doing, Waiting]),
            plan([Done, Done, Doing]),
            // the list sent again changes no step
            plan([Done, Done, Doing]),
            Step::Finish(0.1),
        ],
        &[],
    );
    let progress = run.editor.progress.lock().unwrap().clone();
    let position = |count: &str| {
        progress
            .iter()
            .position(|line| line.contains(count))
            .unwrap_or_else(|| panic!("no {count} in {progress:?}"))
    };
    assert!(position("0 of 3") < position("1 of 3"));
    assert!(position("1 of 3") < position("2 of 3"));
    let journal = run
        .project
        .state(&format!("tasks/{}/journal.md", run.record.id));
    assert_eq!(journal.matches("## step done").count(), 2, "{journal}");
    assert!(
        journal.contains("## step done\n\nrename the model"),
        "{journal}"
    );
}

#[test]
fn with_no_step_list_the_files_written_are_counted() {
    let run = run(
        vec![
            read_whole("src/cancel.txt"),
            Step::Tool(
                "write_file",
                json!({ "path": "src/cancel.txt", "text": "def handle(self):\n    refuse()\n" }),
            ),
            tool_use("Read", json!({ "file_path": "src/cancel.txt" })),
            Step::Finish(0.1),
        ],
        &[],
    );
    let progress = run.editor.progress.lock().unwrap().clone();
    assert!(
        progress.iter().any(|line| line.contains("· 1 file ·")),
        "{progress:?}"
    );
}

#[test]
fn a_task_with_no_event_for_thirty_seconds_says_no_news() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let clock = Arc::new(MovableClock::thanksgiving());
    let moves = |seconds: i64| {
        let clock = clock.clone();
        Step::Do(Arc::new(move || clock.advance(seconds)))
    };
    let agent = Arc::new(ScriptedAgent::playing(vec![
        tool_use("Read", json!({ "file_path": "src/cancel.txt" })),
        // long enough for the follow loop to have taken the event before the clock moves
        Step::Sleep(600),
        moves(29),
        Step::Sleep(600),
        // 29 s of silence is not yet news; 40 s is, and 50 s says it again
        moves(11),
        Step::Sleep(600),
        moves(5),
        Step::Sleep(600),
        moves(5),
        Step::Sleep(600),
        tool_use("Grep", json!({ "pattern": "refuse" })),
        Step::Sleep(600),
        Step::Finish(0.1),
    ]));
    let runner = TaskRunner::open(project.deps_on(editor.clone(), agent, clock)).unwrap();
    runner.run(&order()).unwrap();
    let progress = editor.progress.lock().unwrap().clone();
    let quiet: Vec<&String> = progress
        .iter()
        .filter(|line| line.contains("no news"))
        .collect();
    assert_eq!(quiet.len(), 2, "{progress:?}");
    assert!(quiet[0].contains("no news for 40s"), "{quiet:?}");
    assert!(quiet[1].contains("no news for 50s"), "{quiet:?}");
    assert!(
        progress
            .iter()
            .rev()
            .find(|line| line.contains("searching refuse"))
            .is_some_and(|line| !line.contains("no news")),
        "{progress:?}"
    );
}

/// The task's view in the editor shows the same journal as the file: a command's lines, which
/// the permission tool writes, and the final text posted, reach the editor too.
#[test]
fn a_commands_lines_and_the_final_text_reach_the_editors_journal() {
    let run = run(vec![Step::Bash("ls -a"), Step::Finish(0.1)], &["Deny"]);
    let entries = run.editor.journal_entries.lock().unwrap().clone();
    for wanted in [
        "tool: waiting for you: ls",
        "tool: denied: ls",
        "notify (final text): done",
    ] {
        assert!(
            entries.contains(&wanted.to_string()),
            "{wanted} in {entries:?}"
        );
    }
}

// Resume and the cap across runs (design 2.5). The first run ends as an ask nobody answered
// would leave it: parked `waiting` on its question, with its session kept.

fn open_question() -> OpenQuestion {
    OpenQuestion {
        id: "q1".into(),
        text: "The table is named orders. Rename it to purchases, or keep it?".into(),
        options: vec!["rename the table".into(), "keep the table".into()],
        default: Some("keep the table".into()),
        placed: Default::default(),
    }
}

struct Parked {
    project: TempProject,
    editor: Arc<RecordingEditor>,
    agent: Arc<ScriptedAgent>,
    runner: TaskRunner,
    task: String,
}

/// A task run once with `first` and parked on a question; each later script is a resumed run.
fn parked(first: Vec<Step>, later: Vec<Vec<Step>>) -> Parked {
    parked_in(
        TempProject::with(&[("src/cancel.txt", BOOKING)]),
        first,
        later,
    )
}

/// The same, over the project given.
fn parked_in(project: TempProject, first: Vec<Step>, later: Vec<Vec<Step>>) -> Parked {
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let agent = later
        .into_iter()
        .fold(ScriptedAgent::playing(first), ScriptedAgent::then);
    let agent = Arc::new(agent);
    let runner = TaskRunner::open(project.deps(editor.clone(), agent.clone())).unwrap();
    let ran = runner.run(&order()).unwrap();
    let parked = Parked {
        task: ran.id.clone(),
        project,
        editor,
        agent,
        runner,
    };
    parked.park();
    parked
}

impl Parked {
    /// Parks the task on its question again, as its last record stands.
    fn park(&self) {
        let now = self.record();
        let waiting = TaskRecord {
            state: TaskState::Waiting,
            question: Some(open_question()),
            ..now
        };
        self.runner.deps().tasks.append(&waiting).unwrap();
    }

    fn record(&self) -> TaskRecord {
        let tasks = self.runner.deps().tasks.read().unwrap().tasks;
        tasks.into_iter().find(|task| task.id == self.task).unwrap()
    }

    fn order(&self, answer: &str) -> ResumeOrder {
        ResumeOrder {
            task: self.task.clone(),
            answer: answer.into(),
            edits_since: None,
        }
    }

    fn answer(&self, answer: &str) -> Result<TaskRecord, ResumeRefused> {
        self.runner.answer(&self.order(answer))
    }

    /// The task's rows in the ledger, in dollars, in order.
    fn ledger_rows(&self) -> Vec<f64> {
        self.project
            .state("../ledger.jsonl")
            .lines()
            .map(|line| serde_json::from_str::<Errand>(line).unwrap())
            .filter(|errand| errand.verb == "task")
            .map(|errand| errand.cost_usd.unwrap())
            .collect()
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn an_answer_to_a_waiting_task_resumes_its_session_with_what_is_left_of_the_cap() {
    let parked = parked(vec![Step::Finish(1.12)], vec![vec![Step::Finish(1.50)]]);
    let record = parked.answer("keep the table, but add a TODO").unwrap();

    let requests = parked.agent.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 2);
    let resumed = &requests[1];
    assert_eq!(resumed.task, parked.task);
    assert_eq!(
        resumed.session,
        Session::Resumed(SessionId::parse("s1").unwrap())
    );
    assert!(close(resumed.budget_usd, 0.88), "{}", resumed.budget_usd);
    assert_eq!(resumed.max_turns, 57);
    assert!(
        resumed.prompt.contains(&open_question().text),
        "{}",
        resumed.prompt
    );
    assert!(resumed.prompt.contains("keep the table, but add a TODO"));
    assert_eq!(resumed.system, requests[0].system);
    assert_eq!(record.state, TaskState::Done);
    assert_eq!(record.question, None);
    assert!(
        parked
            .project
            .state(&format!("tasks/{}/journal.md", parked.task))
            .contains("keep the table, but add a TODO")
    );
}

impl Parked {
    /// Records that the person saved, or took back, every file while the task waited.
    fn settle(&self, settled: FilesSettled) {
        let settled = self
            .record()
            .with_files_settled(settled, self.runner.deps().clock.now());
        assert_eq!(settled.state, TaskState::Waiting);
        self.runner.deps().tasks.append(&settled).unwrap();
    }
}

/// 2026-12-04: saving a waiting task's files leaves it waiting; its end, once answered, keeps
/// them when the resumed run wrote nothing more.
#[test]
fn a_task_whose_files_were_saved_while_it_waited_ends_kept() {
    let parked = parked(vec![Step::Finish(0.3)], vec![vec![Step::Finish(0.4)]]);
    parked.settle(FilesSettled::Kept);
    let record = parked.answer("keep the table").unwrap();
    assert_eq!(record.state, TaskState::Kept);
    assert_eq!(parked.record().state, TaskState::Kept);
}

/// A resumed run that writes a file has a file not yet saved: it ends `done`, and saving that
/// file keeps it.
#[test]
fn a_resumed_run_that_writes_again_ends_done_with_nothing_settled() {
    let parked = parked(
        vec![Step::Finish(0.3)],
        vec![vec![
            read_whole("src/cancel.txt"),
            Step::Tool(
                "write_file",
                json!({ "path": "src/cancel.txt", "text": "cancel\n" }),
            ),
            Step::Finish(0.4),
        ]],
    );
    parked.settle(FilesSettled::Kept);
    let record = parked.answer("rename the table").unwrap();
    assert_eq!(record.state, TaskState::Done);
    assert_eq!(record.files_settled, None);
}

/// Undo on a waiting task takes its writes back and leaves it waiting; the answer tells the
/// agent so, so it does not write the same edits again.
#[test]
fn an_undone_waiting_task_is_told_its_writes_were_taken_back_and_ends_undone() {
    let parked = parked(vec![Step::Finish(0.3)], vec![vec![Step::Finish(0.4)]]);
    parked.settle(FilesSettled::Undone);
    let record = parked.answer("do it the other way").unwrap();
    let prompt = parked.agent.requests.lock().unwrap()[1].prompt.clone();
    assert!(
        prompt.contains("took back every file you wrote"),
        "{prompt}"
    );
    assert_eq!(record.state, TaskState::Undone);
}

#[test]
fn a_resumed_run_counts_only_what_the_session_total_grew() {
    let parked = parked(vec![Step::Finish(0.0032)], vec![vec![Step::Finish(0.0040)]]);
    assert!(close(parked.record().cost_usd, 0.0032));
    let record = parked.answer("rename the table").unwrap();
    assert!(close(record.cost_usd, 0.0040), "{}", record.cost_usd);
    assert!(close(record.session_spend.reported_total, 0.0040));
}

#[test]
fn a_run_stopped_before_its_result_is_not_counted_twice_at_the_next_resume() {
    let parked = parked(
        vec![Step::Finish(0.0032)],
        vec![
            vec![a_call_costing("msg_2", 0.0005), Step::Hang],
            vec![Step::Finish(0.0050)],
        ],
    );
    let started = parked.runner.resume(&parked.order("rename it")).unwrap();
    let cancel = started.live.cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        cancel.cancel();
    });
    let stopped = parked.runner.follow(started);
    assert_eq!(stopped.state, TaskState::Stopped);
    assert!(close(stopped.cost_usd, 0.0037), "{}", stopped.cost_usd);
    parked.park();
    let record = parked.answer("rename it, really").unwrap();
    // the session's total is $0.0050, the stopped run's $0.0005 is in it: $0.0013 more
    assert!(close(record.cost_usd, 0.0050), "{}", record.cost_usd);
    let rows = parked.ledger_rows();
    assert_eq!(rows.len(), 3);
    assert!(close(rows[2], 0.0013), "{rows:?}");
}

#[test]
fn the_ledger_rows_of_a_resumed_task_add_up_to_its_record() {
    let parked = parked(
        vec![Step::Finish(0.40)],
        vec![vec![Step::Finish(0.65)], vec![Step::Finish(0.71)]],
    );
    parked.answer("one").unwrap();
    parked.park();
    let record = parked.answer("two").unwrap();
    let rows = parked.ledger_rows();
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert!(close(rows[1], 0.25) && close(rows[2], 0.06), "{rows:?}");
    assert!(close(rows.iter().sum::<f64>(), record.cost_usd));
    assert!(close(record.cost_usd, 0.71));
}

#[test]
fn the_turns_of_each_run_are_added() {
    let parked = parked(vec![Step::Finish(0.1)], vec![vec![Step::Finish(0.2)]]);
    assert_eq!(parked.record().turns, 3);
    assert_eq!(parked.answer("yes").unwrap().turns, 6);
}

#[test]
fn a_task_is_stopped_when_its_spend_reaches_the_cap_across_runs() {
    let parked = parked(
        vec![Step::Finish(1.50)],
        vec![vec![
            a_call_costing("msg_2", 0.30),
            a_call_costing("msg_3", 0.30),
            Step::Hang,
        ]],
    );
    let requests = || parked.agent.requests.lock().unwrap().clone();
    let record = parked.answer("go on").unwrap();
    assert!(close(requests()[1].budget_usd, 0.50));
    assert_eq!(record.state, TaskState::Stopped);
    assert!(close(record.cost_usd, 2.10), "{}", record.cost_usd);
    let finished = parked.editor.finished.lock().unwrap().clone();
    assert_eq!(
        finished.last().unwrap().1,
        "lackey: this task has spent its $2.00 · stopped · 0 files"
    );
}

#[test]
fn a_run_on_a_model_with_no_price_is_charged_its_high_count_so_the_next_run_stops_in_time() {
    // claude reports $0.10 for a run the stream showed worth $1.50 at the dearest price
    let parked = parked(
        vec![
            a_call_on_an_unpriced_model_costing("msg_1", 1.50),
            Step::Finish(0.10),
        ],
        vec![vec![
            a_call_on_an_unpriced_model_costing("msg_2", 0.30),
            tool_use("Read", json!({ "file_path": "src/cancel.txt" })),
            a_call_on_an_unpriced_model_costing("msg_3", 0.30),
            Step::Hang,
        ]],
    );
    let first = parked.record();
    assert!(close(first.cost_usd, 1.50), "{}", first.cost_usd);
    assert_eq!(first.pricing, Pricing::UnknownCountedHigh);
    assert!(close(first.session_spend.counted_since, 1.40));
    let finished = parked.editor.finished.lock().unwrap().clone();
    assert!(
        finished[0]
            .1
            .contains("$1.50 (price unknown, counted high)"),
        "{}",
        finished[0].1
    );

    let requests = || parked.agent.requests.lock().unwrap().clone();
    let record = parked.answer("go on").unwrap();
    assert!(close(requests()[1].budget_usd, 0.50));
    assert_eq!(record.state, TaskState::Stopped);
    assert!(close(record.cost_usd, 2.10), "{}", record.cost_usd);
    assert_eq!(record.pricing, Pricing::UnknownCountedHigh);
    let progress = parked.editor.progress.lock().unwrap().clone();
    assert!(
        progress
            .iter()
            .any(|line| line.contains("$1.80 of $2.00 (price unknown, counted high)")),
        "{progress:#?}"
    );
    assert_eq!(parked.ledger_rows().len(), 2);
    assert!(close(parked.ledger_rows()[0], 1.50));
}

#[test]
fn a_task_with_its_cap_spent_is_not_resumed() {
    let parked = parked(vec![Step::Finish(1.97)], Vec::new());
    let refused = parked.answer("go on").unwrap_err();
    assert_eq!(
        refused.text(),
        "lackey: this task has spent its $2.00 · write a new instruction"
    );
    assert_eq!(parked.agent.requests.lock().unwrap().len(), 1);
    assert_eq!(parked.record().state, TaskState::Waiting);
}

#[test]
fn a_resume_is_refused_while_another_task_runs() {
    let parked = parked(vec![Step::Finish(0.3)], Vec::new());
    let other = TaskRecord::started(
        "t-other",
        "Rename Order to Purchase everywhere.",
        "src/a.txt",
        1,
        "2026-11-26T20:00:00Z".parse().unwrap(),
    );
    parked.runner.deps().tasks.append(&other).unwrap();
    let refused = parked.answer("go on").unwrap_err();
    assert_eq!(
        refused.text(),
        "lackey: busy with \"rename Order to Purchase everywhere\" · send again when it ends"
    );
    assert_eq!(parked.record().state, TaskState::Waiting);
}

#[test]
fn only_a_waiting_task_is_resumed() {
    let parked = parked(vec![Step::Finish(0.3)], Vec::new());
    let done = TaskRecord {
        state: TaskState::Done,
        question: None,
        ..parked.record()
    };
    parked.runner.deps().tasks.append(&done).unwrap();
    assert_eq!(
        parked.answer("go on").unwrap_err().text(),
        format!(
            "lackey: task {} is not waiting for an answer (it is done)",
            parked.task
        )
    );
    let unknown = ResumeOrder {
        task: "t-none".into(),
        ..parked.order("go on")
    };
    assert_eq!(
        parked.runner.answer(&unknown).unwrap_err().text(),
        "lackey: no task t-none"
    );
}

#[test]
fn a_gone_session_offers_the_answer_as_a_new_task() {
    let parked = parked(
        vec![Step::Finish(0.3)],
        vec![vec![Step::Event(AgentEvent::SessionGone)]],
    );
    let record = parked.answer("keep the table").unwrap();
    assert_eq!(record.state, TaskState::Done);
    assert_eq!(record.note.as_deref(), Some("session gone"));
    assert!(close(record.cost_usd, 0.3));
    let finished = parked.editor.finished.lock().unwrap().clone();
    assert_eq!(
        finished.last().unwrap().1,
        "lackey: that session is gone · your answer is offered as a new task"
    );
    assert_eq!(parked.ledger_rows(), [0.3, 0.0]);
}

/// The wording of a gone session is not measured. A resumed run that ends with nothing at all
/// from the agent, whatever it said, never took the answer: nothing ran and nothing is
/// charged, the task waits on its question still, and the next answer resumes it.
#[test]
fn an_answer_the_agent_never_took_leaves_the_task_waiting_and_costs_nothing() {
    let parked = parked(
        vec![Step::Finish(0.3)],
        vec![Vec::new(), vec![Step::Finish(0.5)]],
    );
    let record = parked.answer("keep the table").unwrap();
    assert_eq!(record.state, TaskState::Waiting);
    assert_eq!(record.question, Some(open_question()));
    assert_eq!(record.note.as_deref(), Some("answer not taken"));
    assert!(close(record.cost_usd, 0.3), "{}", record.cost_usd);
    let finished = parked.editor.finished.lock().unwrap().clone();
    assert_eq!(
        finished.last().unwrap().1,
        "lackey: claude ended before it took your answer · nothing was spent · the task still waits; if its session is gone, write a new instruction"
    );
    assert_eq!(parked.ledger_rows(), [0.3, 0.0]);

    let again = parked.answer("keep the table").unwrap();
    assert_eq!(again.state, TaskState::Done);
    assert!(close(again.cost_usd, 0.5), "{}", again.cost_usd);
    assert_eq!(parked.ledger_rows(), [0.3, 0.0, 0.2]);
}

/// A run that began and then ended with no result did run: it is `failed` and charged what was
/// left of the cap, as before.
#[test]
fn a_resumed_run_that_began_and_ended_early_is_failed_and_charged_the_rest() {
    let parked = parked(
        vec![Step::Finish(0.3)],
        vec![vec![tool_use(
            "Read",
            json!({ "file_path": "src/cancel.txt" }),
        )]],
    );
    let record = parked.answer("keep the table").unwrap();
    assert_eq!(record.state, TaskState::Failed);
    assert!(close(record.cost_usd, 2.0), "{}", record.cost_usd);
    assert_eq!(parked.ledger_rows(), [0.3, 1.7]);
}

/// The session id comes back from a file other programs can write, and goes on claude's
/// command line: one that could be read as a flag is never passed.
#[test]
fn a_session_id_that_could_be_a_flag_is_never_passed_to_the_agent() {
    let parked = parked(vec![Step::Finish(0.3)], vec![vec![Step::Finish(0.5)]]);
    let tampered = TaskRecord {
        session_id: Some("--dangerously-skip-permissions".into()),
        ..parked.record()
    };
    parked.runner.deps().tasks.append(&tampered).unwrap();
    let refused = parked.answer("go on").unwrap_err();
    assert_eq!(
        refused,
        ResumeRefused::SessionUnusable {
            task: parked.task.clone()
        }
    );
    assert_eq!(parked.agent.requests.lock().unwrap().len(), 1);
    assert_eq!(parked.record().state, TaskState::Waiting);
}

/// A resumed run that finds itself in another session reports that session's total, which is
/// not the earlier one's going on: it is counted whole ($0.30 + $0.40), not as a difference.
#[test]
fn a_run_in_another_session_is_counted_whole() {
    let parked = parked(
        vec![Step::Finish(0.3)],
        vec![vec![
            Step::Event(AgentEvent::Started {
                session_id: "s-another".into(),
            }),
            Step::Finish(0.4),
        ]],
    );
    let record = parked.answer("go on").unwrap();
    assert!(close(record.cost_usd, 0.7), "{}", record.cost_usd);
    assert_eq!(parked.ledger_rows(), [0.3, 0.4]);
}

/// A process id no process has: a child that ran and was waited for.
fn a_process_that_ended() -> u32 {
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--list")
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let id = child.id();
    child.wait().unwrap();
    id
}

fn another_task_run_by(process: u32) -> TaskRecord {
    TaskRecord::started(
        "t-other",
        "Rename Order to Purchase everywhere.",
        "src/a.txt",
        1,
        "2026-11-26T20:00:00Z".parse().unwrap(),
    )
    .run_by(process)
}

/// A command killed mid-run never writes its task's end. Its record says `running`, but no
/// process runs it: it is recorded `interrupted` and keeps no answer out.
#[test]
fn a_task_whose_process_is_gone_keeps_no_answer_out() {
    let parked = parked(vec![Step::Finish(0.3)], vec![vec![Step::Finish(0.5)]]);
    let tasks = parked.runner.deps().tasks.clone();
    tasks
        .append(&another_task_run_by(a_process_that_ended()))
        .unwrap();
    let record = parked.answer("go on").unwrap();
    assert_eq!(record.state, TaskState::Done);
    let other = tasks.read().unwrap().tasks;
    let other = other.iter().find(|task| task.id == "t-other").unwrap();
    assert_eq!(other.state, TaskState::Interrupted);
    assert!(other.ended.is_some());
}

#[test]
fn a_task_whose_process_still_runs_keeps_an_answer_out() {
    let parked = parked(vec![Step::Finish(0.3)], Vec::new());
    let tasks = parked.runner.deps().tasks.clone();
    tasks
        .append(&another_task_run_by(std::process::id()))
        .unwrap();
    assert!(matches!(
        parked.answer("go on").unwrap_err(),
        ResumeRefused::Busy { .. }
    ));
}

/// A task records the process that follows it, at its start and at each resume.
#[test]
fn a_running_task_names_the_process_that_follows_it() {
    let parked = parked(vec![Step::Finish(0.3)], vec![vec![Step::Finish(0.5)]]);
    assert_eq!(parked.record().runner, Some(std::process::id()));
    assert_eq!(
        parked.answer("go on").unwrap().runner,
        Some(std::process::id())
    );
}

#[test]
fn the_resume_message_names_the_files_still_unsaved() {
    let parked = parked(
        vec![
            read_whole("src/cancel.txt"),
            Step::Tool(
                "write_file",
                json!({ "path": "src/cancel.txt", "text": "def handle(self):\n    refuse()\n" }),
            ),
            Step::Finish(0.3),
        ],
        vec![vec![Step::Finish(0.5)]],
    );
    parked.answer("keep the table").unwrap();
    let prompt = parked.agent.requests.lock().unwrap()[1].prompt.clone();
    assert!(
        prompt.contains("(Read will not show the change): src/cancel.txt"),
        "{prompt}"
    );
    assert!(prompt.contains("Files may have changed since you stopped: read before you write."));
}

/// A resumed task's clock goes on from what its earlier runs took, the wait for the answer left
/// out: 4 minutes run, an hour parked, and the second run starts at 4m00s, not 1h4m.
#[test]
fn a_resumed_tasks_clock_counts_its_earlier_runs_and_not_the_wait() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let clock = Arc::new(MovableClock::thanksgiving());
    let moves = |seconds: i64| {
        let clock = clock.clone();
        Step::Do(Arc::new(move || clock.advance(seconds)))
    };
    let agent = ScriptedAgent::playing(vec![
        tool_use("Read", json!({ "file_path": "src/cancel.txt" })),
        // long enough for the follow loop to have taken the event before the clock moves
        Step::Sleep(300),
        moves(240),
        Step::Sleep(300),
        Step::Finish(0.1),
    ])
    .then(vec![
        tool_use("Grep", json!({ "pattern": "refuse" })),
        Step::Sleep(300),
        Step::Finish(0.1),
    ]);
    let runner =
        TaskRunner::open(project.deps_on(editor.clone(), Arc::new(agent), clock.clone())).unwrap();
    let first = runner.run(&order()).unwrap();
    assert_eq!(first.seconds_run, 240);
    let waiting = TaskRecord {
        state: TaskState::Waiting,
        question: Some(open_question()),
        ..first.clone()
    };
    runner.deps().tasks.append(&waiting).unwrap();
    clock.advance(3600);
    editor.progress.lock().unwrap().clear();

    let resumed = runner
        .answer(&ResumeOrder {
            task: first.id.clone(),
            answer: "keep the table".into(),
            edits_since: None,
        })
        .unwrap();

    let progress = editor.progress.lock().unwrap().clone();
    let searching = progress
        .iter()
        .find(|line| line.contains("searching refuse"))
        .unwrap_or_else(|| panic!("{progress:?}"));
    assert!(searching.ends_with(" \u{b7} 4m00s"), "{searching}");
    assert_eq!(
        resumed.seconds_run, 240,
        "the second run took no time on the clock"
    );
}

/// 2026-12-04: the task's thread read its line, a helper's request changed it and showed it,
/// then the task's thread sent what it had read, and the line said the older thing.
#[test]
fn a_line_held_up_on_its_way_to_the_editor_is_never_overtaken_by_a_newer_one() {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let (reached, first_line_waits) = mpsc::channel();
    let (open_gate, gate) = mpsc::channel();
    let (line_sent, lines_sent) = mpsc::channel();
    let editor = Arc::new(FirstLineHeldAtAGate {
        inner: RecordingEditor::at(&project.root),
        reached: Mutex::new(Some(reached)),
        gate: Mutex::new(Some(gate)),
        line_sent,
    });
    let deps = project.deps(editor.clone(), Arc::new(ScriptedAgent::playing(Vec::new())));
    let live = LiveTask::new(TaskRecord::started(
        "t-1",
        "Refuse late cancellations.",
        "src/cancel.txt",
        1,
        "2026-11-26T20:00:00Z".parse().unwrap(),
    ));
    // a command naming a fenced path is denied at once, and the line says so
    let denied = |command: &str| RequestBody::Permission {
        tool: "Bash".into(),
        input: json!({ "command": command }),
    };
    std::thread::scope(|scope| {
        scope.spawn(|| answer_request(&live, &denied("ls .git"), &deps));
        first_line_waits.recv().unwrap();
        scope.spawn(|| answer_request(&live, &denied("cat .git/config"), &deps));
        // nothing holds the second line up but the first: unheld, it is sent well within this
        let _ = lines_sent.recv_timeout(Duration::from_millis(300));
        open_gate.send(()).unwrap();
    });
    let progress = editor.inner.progress.lock().unwrap().clone();
    assert!(
        progress
            .last()
            .is_some_and(|line| line.contains("denied: cat")),
        "{progress:?}"
    );
}

/// A recording editor whose first status line waits at a gate, after saying it got there.
struct FirstLineHeldAtAGate {
    inner: RecordingEditor,
    reached: Mutex<Option<mpsc::Sender<()>>>,
    gate: Mutex<Option<mpsc::Receiver<()>>>,
    line_sent: mpsc::Sender<()>,
}

impl Editor for FirstLineHeldAtAGate {
    fn progress(&self, task: &str, progress: &TaskProgress) {
        // taken first: a guard in the `if let` would keep the next line out while this one waits
        let first = self.reached.lock().unwrap().take();
        if let Some(reached) = first {
            reached.send(()).unwrap();
            let gate = self.gate.lock().unwrap().take().unwrap();
            gate.recv().unwrap();
        }
        self.inner.progress(task, progress);
        let _ = self.line_sent.send(());
    }

    fn notify(&self, text: &str) {
        self.inner.notify(text);
    }

    fn mark(&self, task: &str, file: &Path, line: u32, text: &str, severity: MarkSeverity) {
        self.inner.mark(task, file, line, text, severity);
    }

    fn ghost(&self, file: &Path, line: u32, lines: &[String]) {
        self.inner.ghost(file, line, lines);
    }

    fn file_now(&self, file: &Path) -> FileNow {
        self.inner.file_now(file)
    }

    fn write_file(&self, task: &str, file: &Path, text: &str, expected: &FileNow) -> Written {
        self.inner.write_file(task, file, text, expected)
    }

    fn reply(&self, reply: &TaskReply) -> sorcerer_core::Result<ReplyPlace> {
        self.inner.reply(reply)
    }

    fn ask(&self, task: &TaskRecord, question: &OpenQuestion, wait: Duration) -> Asked {
        self.inner.ask(task, question, wait)
    }

    fn ask_permission(&self, task: &str, ask: &PermissionAsk, wait: Duration) -> Option<String> {
        self.inner.ask_permission(task, ask, wait)
    }

    fn edits_since_look(&self, task: &str) -> Vec<FileEdit> {
        self.inner.edits_since_look(task)
    }

    fn finished(&self, task: &TaskRecord, done_text: &str) {
        self.inner.finished(task, done_text);
    }
}

// Continuing a finished task (R12 with R13): a new task on the earlier task's session, with a
// full cap of its own counted from the session's total when it starts; the day's cap holds.

/// The instruction that continues the task of [`order`].
fn follow_up() -> TaskOrder {
    TaskOrder {
        instruction: "And log each refusal.".into(),
        ..order()
    }
}

/// A runner whose first task ran its script and is done.
struct AfterAFinishedTask {
    _project: TempProject,
    runner: TaskRunner,
    agent: Arc<ScriptedAgent>,
    editor: Arc<RecordingEditor>,
    earlier: TaskRecord,
}

impl AfterAFinishedTask {
    /// What each of the ledger's task rows cost, in order.
    fn ledger_rows(&self) -> Vec<f64> {
        let errands = self.runner.deps().ledger.read().unwrap().errands;
        errands
            .iter()
            .filter(|errand| errand.verb == "task")
            .filter_map(|errand| errand.cost_usd)
            .collect()
    }

    /// The last message a task ended with.
    fn last_end_text(&self) -> String {
        self.editor
            .finished
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .1
            .clone()
    }
}

/// The first task runs `first` and is done; the agent plays `next` on its next run.
fn after_a_finished_task(first: Vec<Step>, next: Vec<Step>) -> AfterAFinishedTask {
    let project = TempProject::with(&[("src/cancel.txt", BOOKING)]);
    let editor = Arc::new(RecordingEditor::at(&project.root));
    let agent = Arc::new(ScriptedAgent::playing(first).then(next));
    let runner = TaskRunner::open(project.deps(editor.clone(), agent.clone())).unwrap();
    let earlier = runner.run(&order()).unwrap();
    assert_eq!(earlier.state, TaskState::Done);
    AfterAFinishedTask {
        _project: project,
        runner,
        agent,
        editor,
        earlier,
    }
}

fn continued(runner: &TaskRunner, earlier: &str) -> Result<TaskRecord, TaskRefused> {
    let started = runner.continue_with(&follow_up(), earlier, |_| {})?;
    Ok(runner.follow(started))
}

#[test]
fn a_continuing_task_has_its_own_cap() {
    let AfterAFinishedTask {
        runner,
        agent,
        earlier,
        _project,
        ..
    } = after_a_finished_task(vec![Step::Finish(1.71)], vec![Step::Finish(2.21)]);
    let record = continued(&runner, &earlier.id).unwrap();
    let requests = agent.requests.lock().unwrap().clone();
    assert_eq!(
        requests[1].session,
        Session::Resumed(SessionId::parse("s1").unwrap())
    );
    // a full $2, not the $0.29 the earlier task left
    assert!(
        close(requests[1].budget_usd, 2.0),
        "{}",
        requests[1].budget_usd
    );
    assert!(close(record.cost_usd, 0.50), "{}", record.cost_usd);
    assert!(close(record.session_spend.reported_total, 2.21));
    assert_eq!(record.continues.as_deref(), Some(earlier.id.as_str()));
    assert_ne!(record.id, earlier.id);
    let rows: Vec<f64> = runner
        .deps()
        .ledger
        .read()
        .unwrap()
        .errands
        .iter()
        .filter(|errand| errand.verb == "task")
        .filter_map(|errand| errand.cost_usd)
        .collect();
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(close(rows[0], 1.71) && close(rows[1], 0.50), "{rows:?}");
}

#[test]
fn a_continuing_task_is_stopped_at_its_own_cap() {
    let AfterAFinishedTask {
        runner,
        earlier,
        _project,
        ..
    } = after_a_finished_task(
        vec![Step::Finish(1.71)],
        vec![
            a_call_costing("msg_2", 1.50),
            a_call_costing("msg_3", 0.60),
            Step::Hang,
        ],
    );
    let record = continued(&runner, &earlier.id).unwrap();
    assert_eq!(record.state, TaskState::Stopped);
    assert!(close(record.cost_usd, 2.10), "{}", record.cost_usd);
}

#[test]
fn a_task_that_did_not_finish_its_turn_is_not_continued() {
    let AfterAFinishedTask {
        runner,
        agent,
        earlier,
        _project,
        ..
    } = after_a_finished_task(vec![Step::Finish(0.3)], Vec::new());
    let undone = TaskRecord {
        state: TaskState::Undone,
        ..earlier.clone()
    };
    runner.deps().tasks.append(&undone).unwrap();
    let refused = continued(&runner, &earlier.id).unwrap_err();
    assert_eq!(
        refused.text(),
        format!(
            "lackey: task {} cannot be continued \u{b7} do this as a new task",
            earlier.id
        )
    );
    assert_eq!(agent.requests.lock().unwrap().len(), 1);
}

/// A task that carried the session on and finished is the one the next instruction continues:
/// it counts from where that task left the session, so neither earlier task is charged again.
#[test]
fn a_task_that_continued_and_finished_is_continued_from_where_it_left_the_session() {
    let after = after_a_finished_task(vec![Step::Finish(1.71)], vec![Step::Finish(2.01)]);
    after
        .agent
        .later_runs
        .lock()
        .unwrap()
        .push_back(vec![Step::Finish(2.51)]);
    let second = continued(&after.runner, &after.earlier.id).unwrap();
    let third = continued(&after.runner, &second.id).unwrap();
    assert_eq!(third.continues.as_deref(), Some(second.id.as_str()));
    assert!(close(third.cost_usd, 0.50), "{}", third.cost_usd);
    let rows = after.ledger_rows();
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert!(
        close(rows[0], 1.71) && close(rows[1], 0.30) && close(rows[2], 0.50),
        "{rows:?}"
    );
}

/// Only the latest task asked in the file can be continued (R4). Once a later task there was
/// undone, the finished task before it is not reached back for, even by its own offer: its
/// session remembers the work the person threw away.
#[test]
fn a_finished_task_with_a_later_undone_task_in_its_file_is_not_continued() {
    let after = after_a_finished_task(vec![Step::Finish(1.71)], vec![Step::Finish(2.01)]);
    let second = continued(&after.runner, &after.earlier.id).unwrap();
    let undone = TaskRecord {
        state: TaskState::Undone,
        ..second.clone()
    };
    after.runner.deps().tasks.append(&undone).unwrap();
    for earlier in [&after.earlier.id, &second.id] {
        let refused = continued(&after.runner, earlier).unwrap_err();
        assert_eq!(
            refused.text(),
            format!("lackey: task {earlier} cannot be continued \u{b7} do this as a new task")
        );
    }
    assert_eq!(after.agent.requests.lock().unwrap().len(), 2);
}

/// A continue whose instruction is written in another file than the earlier task's is refused:
/// only the latest task asked in the instruction's own file can be carried on, so a session is
/// never carried into a file whose own latest task it is not.
#[test]
fn a_continue_from_another_file_is_refused() {
    let after = after_a_finished_task(vec![Step::Finish(0.3)], vec![Step::Finish(0.4)]);
    let elsewhere = TaskOrder {
        file: "src/refund.txt".into(),
        ..follow_up()
    };
    let refused = after
        .runner
        .continue_with(&elsewhere, &after.earlier.id, |_| {});
    assert!(matches!(refused, Err(TaskRefused::CannotContinue { .. })));
    assert_eq!(after.agent.requests.lock().unwrap().len(), 1);
}

/// A finished task is not continued once a newer task in its file finished too: an offer left
/// from before is refused, and the newer task is the one to carry on.
#[test]
fn a_finished_task_is_not_continued_once_a_later_task_in_its_file_finished() {
    let after = after_a_finished_task(vec![Step::Finish(0.3)], vec![Step::Finish(0.4)]);
    let newer = after.runner.run(&follow_up()).unwrap();
    assert_eq!(newer.state, TaskState::Done);
    let refused = continued(&after.runner, &after.earlier.id).unwrap_err();
    assert!(matches!(refused, TaskRefused::CannotContinue { .. }));
    assert_eq!(after.agent.requests.lock().unwrap().len(), 2);
}

/// A task that carried the session on and waits on its question still holds it: its answer
/// resumes that session and counts from its own record, so no other task runs on it meanwhile.
#[test]
fn a_session_a_waiting_task_holds_is_not_continued() {
    let after = after_a_finished_task(vec![Step::Finish(0.3)], Vec::new());
    let waiting = TaskRecord {
        id: "t-waits".into(),
        state: TaskState::Waiting,
        continues: Some(after.earlier.id.clone()),
        ..after.earlier.clone()
    };
    after.runner.deps().tasks.append(&waiting).unwrap();
    let refused = continued(&after.runner, &after.earlier.id).unwrap_err();
    assert_eq!(
        refused.text(),
        format!(
            "lackey: task {} cannot be continued \u{b7} do this as a new task",
            after.earlier.id
        )
    );
    assert_eq!(after.agent.requests.lock().unwrap().len(), 1);
}

/// The earlier task's session is gone (claude deletes old sessions): nothing ran, so nothing
/// is charged, the new task is `failed` and says what to do, and the session is not tried
/// again.
#[test]
fn a_continuing_task_whose_session_is_gone_fails_and_costs_nothing() {
    let after = after_a_finished_task(
        vec![Step::Finish(0.3)],
        vec![Step::Event(AgentEvent::SessionGone)],
    );
    let record = continued(&after.runner, &after.earlier.id).unwrap();
    assert_eq!(record.state, TaskState::Failed);
    assert_eq!(record.note.as_deref(), Some("session gone"));
    assert!(close(record.cost_usd, 0.0), "{}", record.cost_usd);
    assert_eq!(
        after.last_end_text(),
        "lackey: the earlier task could not be continued (its session is gone) · nothing was spent · do this as a new task"
    );
    assert_eq!(after.ledger_rows(), [0.3, 0.0]);

    let refused = continued(&after.runner, &after.earlier.id).unwrap_err();
    assert!(matches!(refused, TaskRefused::CannotContinue { .. }));
    assert_eq!(after.agent.requests.lock().unwrap().len(), 2);
}

/// The wording of a gone session is not measured. A run that was to carry a task on and ends
/// with nothing at all from the agent ran nothing: it is not charged the $2 an early end is.
#[test]
fn a_continuing_run_nothing_came_from_fails_and_costs_nothing() {
    let after = after_a_finished_task(vec![Step::Finish(0.3)], Vec::new());
    let record = continued(&after.runner, &after.earlier.id).unwrap();
    assert_eq!(record.state, TaskState::Failed);
    assert_eq!(record.note.as_deref(), Some("not continued"));
    assert!(close(record.cost_usd, 0.0), "{}", record.cost_usd);
    assert_eq!(
        after.last_end_text(),
        "lackey: the earlier task could not be continued · nothing was spent · do this as a new task"
    );
    assert_eq!(after.ledger_rows(), [0.3, 0.0]);
}
