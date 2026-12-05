//! lackey's language server over an in-memory connection, driven by a small editor that
//! applies the edits it is sent, with Jev, the researcher and the agent as doubles: the walk of
//! the design (a claim checked on save, offered, done as a task that writes, asks and runs a
//! command once, then shown, diffed and undone), a stub offered by rule, a question answered and
//! kept, an untrusted project. No model is called.
#![allow(clippy::too_many_lines)]
mod support;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use lackey::domain::agent_event::AgentEvent;
use lackey::domain::plan::{Step as PlanStep, StepState};
use serde_json::json;
use support::{
    Doubles, ScriptedAgent, Served, Step, StubJev, StubResearcher, TempProject, WAIT, path_of,
    read_whole, served, served_handling, served_paced, tool_use,
};

const FILE: &str = "src/cancel_booking.py";
const BEFORE: &str = "class CancelBooking:\n    def handle(self, booking_id):\n        \"\"\"Cancel a booking.\n\n        \"\"\"\n        self.bookings.delete(booking_id)\n";
const CLAIM: &str = "        Cancelling less than two hours before the slot should be refused.\n";
const AFTER: &str = "class CancelBooking:\n    def handle(self, booking_id):\n        \"\"\"Cancel a booking.\n\n        Cancelling less than two hours before the slot should be refused.\n        \"\"\"\n        if self.clock.too_late(booking_id):\n            raise TooLateToCancel()\n        self.bookings.delete(booking_id)\n";

fn with_claim() -> String {
    BEFORE.replace("\n\n        \"\"\"", &format!("\n\n{CLAIM}        \"\"\""))
}

fn wrong_verdict() -> String {
    json!({
        "verdict": "wrong",
        "why": "handle deletes any booking it finds",
        "evidence": [{ "path": FILE, "unit": null, "line": 7 }],
    })
    .to_string()
}

/// Waits until the server's state file holds `wanted`.
fn state_holds(project: &TempProject, served: &Served, file: &str, wanted: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !project.state(file).contains(wanted) {
        assert!(
            Instant::now() < deadline,
            "{file} never held {wanted}: {}",
            project.state(file)
        );
        served.settle(Duration::from_millis(50));
    }
}

/// The instruction's file is unsaved while a task runs (the claim was typed), so a `Read` shows
/// the disk and a `write_file` over it is refused: the agent changes it with `edit_file`, here
/// from the claim to `AFTER`.
fn edit_to_after() -> Step {
    edit_to_after_ending("\n")
}

/// The same, the last line ending in `end`.
fn edit_to_after_ending(end: &str) -> Step {
    Step::Tool(
        "edit_file",
        json!({
            "path": FILE,
            "old": "        self.bookings.delete(booking_id)\n",
            "new": format!("        if self.clock.too_late(booking_id):\n            raise TooLateToCancel()\n        self.bookings.delete(booking_id){end}"),
        }),
    )
}

fn walk_agent() -> Arc<ScriptedAgent> {
    Arc::new(ScriptedAgent::playing(vec![
        tool_use("Read", json!({ "file_path": FILE })),
        read_whole(FILE),
        Step::Tool("write_file", json!({ "path": FILE, "text": AFTER })),
        Step::Hook,
        Step::Tool(
            "ask",
            json!({ "question": "A clock?", "options": ["inject a clock port", "call datetime.now() in handle"] }),
        ),
        Step::Bash("uv run pytest -q"),
        Step::Tool(
            "notify",
            json!({ "text": "late cancellations are refused" }),
        ),
        Step::Finish(0.71),
    ]))
}

#[test]
fn a_claim_checked_on_save_is_offered_done_as_a_task_shown_diffed_and_undone() {
    let project = TempProject::with(&[(FILE, BEFORE)]);
    let agent = walk_agent();
    let jev = Arc::new(StubJev::saying("claim", 0.91, 0.82));
    let s = served(
        &project.root,
        Doubles {
            agent: agent.clone(),
            decider: Some(jev.clone()),
            researcher: Some(Arc::new(StubResearcher::replying(&wrong_verdict()))),
        },
    );
    s.open(FILE);
    s.settle(Duration::from_millis(100));

    // 0:00 the person writes the sentence; on idle Jev says claim: nothing shows yet
    s.type_text(FILE, &with_claim());
    state_holds(
        &project,
        &s,
        "regions.json",
        "Cancelling less than two hours",
    );
    assert!(jev.asked.lock().unwrap().iter().any(|q| q.kind == "kind"));

    // 0:08 a save checks it: the verdict in the margin, and the offer
    s.save(FILE);
    let marks = s.marks_until(FILE, |marks| {
        marks.iter().any(|m| m.message.starts_with("does not hold"))
    });
    let verdict = marks
        .iter()
        .find(|m| m.message.starts_with("does not hold"))
        .unwrap();
    assert_eq!(verdict.range.start.line, 4);
    assert!(
        verdict
            .message
            .contains("handle deletes any booking it finds"),
        "{}",
        verdict.message
    );
    let titles = s.titles(FILE, 5);
    for title in [
        "lackey: do this: \u{201c}cancelling less than two hours before the slot…\u{201d} · ~$0.50 · sonnet",
        "lackey: Show code",
        "lackey: Dismiss",
        "lackey: this was a claim",
        "lackey: this was nothing",
    ] {
        assert!(titles.contains(&title.to_string()), "{title} in {titles:?}");
    }

    // 0:15 do this: the task writes, asks on a line, asks before a command, says it is done
    s.picks
        .borrow_mut()
        .push_back("Always for this project (uv run pytest -q)".into());
    s.run_action(FILE, 5, "lackey: do this");
    let asks = s.shown_message("lackey asks (");
    assert!(asks.contains("): A clock? · "), "{asks}");
    // no Jev placed it: it waits on the instruction's line with its options (R6)
    assert!(
        s.titles(FILE, 5)
            .contains(&"lackey: answer \"inject a clock port\"".to_string())
    );
    s.run_action(FILE, 5, "lackey: answer \"inject a clock port\"");
    assert_eq!(
        s.shown_message("lackey: late"),
        "lackey: late cancellations are refused"
    );
    let done = s.shown_message("lackey: done");
    assert!(
        done.starts_with(
            "lackey: done · cancelling less than two hours before the slot… · 1 file, 1 not saved · $0.71"
        ),
        "{done}"
    );
    assert_eq!(s.text(FILE).as_deref(), Some(AFTER));
    let replies: Vec<String> = agent
        .replies()
        .into_iter()
        .map(|reply| reply.text)
        .collect();
    assert_eq!(
        replies[1],
        format!("written: {FILE} (in the editor, unsaved)")
    );
    assert_eq!(replies[3], "the person answered: inject a clock port");
    assert!(
        replies[4].contains(r#""behavior":"allow""#),
        "{}",
        replies[4]
    );
    assert_eq!(
        s.picked_questions.borrow()[0],
        "lackey wants to run: uv run pytest -q"
    );
    assert!(
        project
            .state("permissions.json")
            .contains("uv run pytest -q")
    );

    // 1:50 the mark on the first changed line, and its actions
    let marks = s.marks_until(FILE, |marks| {
        marks
            .iter()
            .any(|m| m.message.starts_with("\u{2726} lackey changed"))
    });
    let task_mark = marks
        .iter()
        .find(|m| m.message.starts_with("\u{2726} lackey changed"))
        .unwrap();
    assert_eq!(task_mark.range.start.line, 6);
    let titles = s.titles(FILE, 7);
    for title in [
        "lackey: Show diff",
        "lackey: Undo this task",
        "lackey: Show journal",
    ] {
        assert!(titles.contains(&title.to_string()), "{title} in {titles:?}");
    }
    s.run_action(FILE, 7, "lackey: Show diff");
    let diff = s.notification("sorcerer/showDiff");
    assert_eq!(diff["uri"], s.uri(FILE));
    assert_eq!(diff["before"], with_claim());

    // undo: the buffer back to the person's text before the task
    s.run_action(FILE, 7, "lackey: Undo this task");
    assert!(
        s.shown_message("lackey: undid")
            .starts_with("lackey: undid cancelling")
    );
    assert_eq!(s.text(FILE).as_deref(), Some(with_claim().as_str()));
    state_holds(&project, &s, "tasks.jsonl", r#""state":"undone""#);
    s.marks_until(FILE, |marks| {
        !marks.iter().any(|m| m.message.starts_with("\u{2726}"))
    });
    s.stop();
}

#[test]
fn saving_every_file_a_task_changed_keeps_it() {
    let project = TempProject::with(&[(FILE, BEFORE)]);
    // the instruction is unsaved: the first write is refused with the buffer, the second lands
    let agent = Arc::new(ScriptedAgent::playing(vec![
        edit_to_after(),
        Step::Finish(0.3),
    ]));
    let s = served(
        &project.root,
        Doubles {
            agent,
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.open(FILE);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    let marks = s.marks_until(FILE, |marks| {
        marks.iter().any(|m| m.message.starts_with("I can do this"))
    });
    assert_eq!(marks[0].severity, Some(lsp_types::DiagnosticSeverity::HINT));
    s.run_action(FILE, 5, "lackey: do this");
    s.shown_message("lackey: done");
    assert_eq!(s.shown_count("lackey: done"), 0, "the done message, once");
    let marks = s.marks_until(FILE, |marks| {
        marks.iter().any(|m| m.message.starts_with("\u{2726}"))
    });
    let done = marks
        .iter()
        .find(|m| m.message.starts_with("\u{2726}"))
        .unwrap();
    assert_eq!(done.range.start.line + 1, 7, "on the first changed line");
    s.save(FILE);
    state_holds(&project, &s, "tasks.jsonl", r#""state":"kept""#);
    s.marks_until(FILE, |marks| {
        !marks.iter().any(|m| m.message.starts_with("\u{2726}"))
    });
    s.stop();
}

#[test]
fn on_a_two_file_task_the_asked_file_counts_the_files_and_the_other_says_other_file() {
    // the agent writes the test file first: the order of writes does not decide which is asked
    const TEST_FILE: &str = "src/cancel_booking__test.py";
    const TEST_BEFORE: &str = "def test_nothing():\n    pass\n";
    const TEST_AFTER: &str =
        "def test_nothing():\n    pass\n\n\ndef test_too_late():\n    assert True\n";
    let project = TempProject::with(&[(FILE, BEFORE), (TEST_FILE, TEST_BEFORE)]);
    let agent = Arc::new(ScriptedAgent::playing(vec![
        read_whole(TEST_FILE),
        Step::Tool(
            "write_file",
            json!({ "path": TEST_FILE, "text": TEST_AFTER }),
        ),
        edit_to_after(),
        Step::Finish(0.1),
    ]));
    let s = served(
        &project.root,
        Doubles {
            agent,
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.open(FILE);
    s.open(TEST_FILE);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| {
        marks.iter().any(|m| m.message.starts_with("I can do this"))
    });
    s.run_action(FILE, 5, "lackey: do this");
    s.shown_message("lackey: done");
    let task_mark = |file: &str| {
        s.marks_until(file, |marks| {
            marks.iter().any(|m| m.message.starts_with("\u{2726}"))
        })
        .into_iter()
        .find(|m| m.message.starts_with("\u{2726}"))
        .unwrap()
        .message
    };
    let asked = task_mark(FILE);
    let other = task_mark(TEST_FILE);
    assert!(asked.contains("· 2 files ·"), "{asked}");
    assert!(other.contains("· asked in another file ·"), "{other}");
    s.stop();
}

#[test]
fn a_final_newline_the_editor_adds_to_a_write_is_nobodys_edit() {
    // the agent's edit leaves the text without a final newline; the editor, like Neovim,
    // reports one
    let project = TempProject::with(&[(FILE, BEFORE)]);
    let agent = Arc::new(ScriptedAgent::playing(vec![
        edit_to_after_ending(""),
        Step::Hook,
        Step::Finish(0.3),
    ]));
    let s = served(
        &project.root,
        Doubles {
            agent: agent.clone(),
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.adds_final_newline.set(true);
    s.open(FILE);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| {
        marks.iter().any(|m| m.message.starts_with("I can do this"))
    });
    s.run_action(FILE, 5, "lackey: do this");
    s.shown_message("lackey: done");
    assert_eq!(s.text(FILE).as_deref(), Some(AFTER));
    let replies: Vec<String> = agent.replies().into_iter().map(|r| r.text).collect();
    assert_eq!(replies[1], "", "no edits are fed to the agent: {replies:?}");
    s.marks_until(FILE, |marks| {
        marks.iter().any(|m| m.message.starts_with("\u{2726}"))
    });

    s.run_action(FILE, 7, "lackey: Undo this task");
    assert!(
        s.shown_message("lackey: undid")
            .starts_with("lackey: undid"),
    );
    assert_eq!(s.text(FILE).as_deref(), Some(with_claim().as_str()));
    let task_dir = std::fs::read_dir(project.root.join(".sorcerer/state/lackey/tasks"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let journal = std::fs::read_to_string(task_dir.join("journal.md")).unwrap();
    assert!(!journal.contains("## edits"), "{journal}");
    s.stop();
}

#[test]
fn a_line_a_sorcerer_server_landed_is_not_triaged_and_the_persons_is() {
    use lsp_types::{
        DocumentChangeOperation, DocumentChanges, OneOf, OptionalVersionedTextDocumentIdentifier,
        TextDocumentEdit, TextEdit, WorkspaceEdit,
    };
    let project = TempProject::with(&[(FILE, BEFORE)]);
    let jev = Arc::new(StubJev::saying("aside", 0.9, 0.2));
    let s = served(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::playing(Vec::new())),
            decider: Some(jev.clone()),
            researcher: None,
        },
    );
    s.open(FILE);
    s.settle(Duration::from_millis(100));

    // a sibling server (conjure, say) notes its edit, then the editor reports it as a change
    let landed = "        self.clock.tick(booking_id)\n";
    let edit = WorkspaceEdit {
        document_changes: Some(DocumentChanges::Operations(vec![
            DocumentChangeOperation::Edit(TextDocumentEdit {
                text_document: OptionalVersionedTextDocumentIdentifier {
                    uri: sorcerer_lsp::uri_of(&s.path(FILE)),
                    version: None,
                },
                edits: vec![OneOf::Left(TextEdit {
                    range: lsp_types::Range::default(),
                    new_text: landed.into(),
                })],
            }),
        ])),
        ..WorkspaceEdit::default()
    };
    sorcerer_lsp::tool_edits::note_tool_edit(
        &project.root.join(".sorcerer/state"),
        &edit,
        std::time::SystemTime::now(),
    );
    let by_the_tool = BEFORE.replace(
        "        self.bookings.delete",
        &format!("{landed}        self.bookings.delete"),
    );
    s.type_text(FILE, &by_the_tool);
    s.settle(Duration::from_millis(400));
    assert!(
        jev.asked.lock().unwrap().is_empty(),
        "Jev was asked about the tool's line"
    );

    // the person types a line of their own: that one is triaged
    let by_the_person = by_the_tool.replace(
        "        self.bookings.delete",
        "        self.audit.log(booking_id)\n        self.bookings.delete",
    );
    s.type_text(FILE, &by_the_person);
    state_holds(&project, &s, "regions.json", "self.audit.log");
    assert!(!project.state("regions.json").contains("self.clock.tick"));
    s.stop();
}

#[test]
fn a_stub_is_offered_by_rule_with_no_jev() {
    let project = TempProject::with(&[("src/cart.py", "def total(cart):\n    return 1\n")]);
    let s = served(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::default()),
            decider: None,
            researcher: None,
        },
    );
    s.open("src/cart.py");
    s.settle(Duration::from_millis(100));
    s.type_text(
        "src/cart.py",
        "def total(cart):\n    return 1\n\n\ndef tax(cart):\n    pass\n",
    );
    let marks = s.marks_until("src/cart.py", |marks| !marks.is_empty());
    assert!(
        marks[0]
            .message
            .starts_with("I can do this: fill in tax · ~$0.50 · sonnet"),
        "{marks:?}"
    );
    assert_eq!(marks[0].range.start.line, 4);
    s.stop();
}

#[test]
fn a_stub_typed_before_the_server_saw_the_file_is_offered() {
    // VS Code starts the server without waiting; a buffer edited meanwhile (or restored
    // unsaved) is opened with the edit already in it
    let project = TempProject::with(&[("src/cart.py", "def total(cart):\n    return 1\n")]);
    let s = served(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::default()),
            decider: None,
            researcher: None,
        },
    );
    s.open_unsaved(
        "src/cart.py",
        "def total(cart):\n    return 1\n\n\ndef tax(cart):\n    pass\n",
    );
    let marks = s.marks_until("src/cart.py", |marks| !marks.is_empty());
    assert!(marks[0].message.starts_with("I can do this"), "{marks:?}");
    assert_eq!(marks[0].range.start.line, 4);
    s.stop();
}

#[test]
fn an_ask_typed_over_two_saves_is_offered_whole() {
    let before = "def total(cart):\n    return 1\n";
    let project = TempProject::with(&[("src/cart.py", before)]);
    let s = served(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::default()),
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.open("src/cart.py");
    s.settle(Duration::from_millis(100));
    let first = format!("{before}\n\n# Refuse it.\n");
    s.type_text("src/cart.py", &first);
    s.marks_until("src/cart.py", |marks| {
        marks.iter().any(|m| m.message.starts_with("I can do this"))
    });
    s.type_text("src/cart.py", &format!("{first}# Say so in the failure.\n"));
    let marks = s.marks_until("src/cart.py", |marks| {
        marks
            .iter()
            .any(|m| m.message.contains("Say so in the failure"))
    });
    let offer = marks
        .iter()
        .find(|m| m.message.starts_with("I can do this"))
        .unwrap();
    let first_line = offer.message.lines().next().unwrap();
    assert!(
        first_line.starts_with("I can do this: \u{201c}refuse it\u{201d}"),
        "{first_line}"
    );
    s.stop();
}

#[test]
fn a_stub_and_its_comment_on_one_line_offer_one_row_of_each() {
    let project = TempProject::with(&[("src/cart.py", "def total(cart):\n    return 1\n")]);
    let jev = Arc::new(StubJev::saying("instruction", 0.9, 0.9));
    let s = served(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::default()),
            decider: Some(jev),
            researcher: None,
        },
    );
    s.open("src/cart.py");
    s.settle(Duration::from_millis(100));
    s.type_text(
        "src/cart.py",
        "def total(cart):\n    return 1\n\n\ndef tax(cart):\n    # The cart's tax: 20% of its total, rounded to the cent.\n    pass\n",
    );
    state_holds(&project, &s, "regions.json", "\"comment\"");
    let marks = s.marks_until("src/cart.py", |marks| !marks.is_empty());
    let offers = marks
        .iter()
        .filter(|m| m.message.starts_with("I can do this"))
        .count();
    assert_eq!(offers, 1, "{marks:?}");
    let titles = s.titles("src/cart.py", 6);
    for title in [
        "lackey: do this: fill in tax · ~$0.50 · sonnet",
        "lackey: Dismiss",
        "lackey: this was an instruction",
    ] {
        let rows = titles.iter().filter(|t| *t == title).count();
        assert_eq!(rows, 1, "{title} in {titles:?}");
    }
    s.stop();
}

#[test]
fn a_question_answered_on_save_with_no_placement_is_put_inline_by_its_action() {
    let text = "def total(cart):\n    return sum(cart)\n";
    let asked = "def total(cart):\n    # why is the tax not in here?\n    return sum(cart)\n";
    let project = TempProject::with(&[("src/cart.py", text), ("src/tax.py", "RATE = 2\n")]);
    let s = served(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::default()),
            decider: Some(Arc::new(StubJev::saying("question", 0.95, 0.9))),
            researcher: Some(Arc::new(StubResearcher::replying(
                "Tax is added at checkout (src/tax.py:1).",
            ))),
        },
    );
    s.open("src/cart.py");
    s.settle(Duration::from_millis(100));
    s.type_text("src/cart.py", asked);
    state_holds(&project, &s, "regions.json", "why is the tax");
    s.save("src/cart.py");
    let marks = s.marks_until("src/cart.py", answered);
    assert!(
        marks[0]
            .message
            .starts_with("Tax is added at checkout (src/tax.py:1).\n$0.02"),
        "{}",
        marks[0].message
    );
    let related = marks[0].related_information.as_ref().unwrap();
    assert_eq!(related[0].message, "src/tax.py:1");
    s.run_action("src/cart.py", 2, "lackey: Put inline");
    s.settle(Duration::from_millis(300));
    assert_eq!(
        s.text("src/cart.py").as_deref(),
        Some(
            "def total(cart):\n    # why is the tax not in here?\n    # Tax is added at checkout (src/tax.py:1).\n    # \u{2014} lackey \u{b7} sonnet \u{b7} $0.02 \u{b7} 2026-11-26\n    return sum(cart)\n"
        )
    );
    s.stop();
}

/// 2026-11-30: a question sat on its line with no mark, and nothing said it is answered when
/// the file is saved.
#[test]
fn an_unanswered_question_says_it_is_answered_at_save() {
    let project = TempProject::with(&[("src/cart.py", CART)]);
    let (s, _) = question_served(&project, StubResearcher::replying("Tax is added."));
    s.open("src/cart.py");
    s.settle(Duration::from_millis(100));
    s.type_text("src/cart.py", ASKED);
    let marks = s.marks_until("src/cart.py", |marks| !marks.is_empty());
    assert_eq!(marks.len(), 1);
    assert_eq!(
        marks[0].message,
        "a question \u{b7} I answer it when you save"
    );
    assert_eq!(marks[0].severity, Some(lsp_types::DiagnosticSeverity::HINT));
    s.stop();
}

#[test]
fn the_answer_replaces_the_at_save_mark() {
    let project = TempProject::with(&[("src/cart.py", CART)]);
    let (s, _) = question_served(&project, StubResearcher::replying("Tax is added."));
    s.open("src/cart.py");
    s.settle(Duration::from_millis(100));
    s.type_text("src/cart.py", ASKED);
    s.marks_until("src/cart.py", |marks| !marks.is_empty());
    s.save("src/cart.py");
    let marks = s.marks_until("src/cart.py", |marks| {
        marks
            .iter()
            .any(|mark| mark.message.starts_with("Tax is added"))
    });
    assert_eq!(marks.len(), 1, "{marks:?}");
    s.stop();
}

/// The answer is running: its line says `researching…`, not also that it is answered at save.
#[test]
fn a_question_whose_answer_is_running_does_not_also_say_at_save() {
    let project = TempProject::with(&[("src/cart.py", CART)]);
    let (s, _) = question_served(
        &project,
        StubResearcher::replying("Tax is added.").taking(Duration::from_millis(600)),
    );
    s.open("src/cart.py");
    s.settle(Duration::from_millis(100));
    s.type_text("src/cart.py", ASKED);
    s.marks_until("src/cart.py", |marks| !marks.is_empty());
    s.save("src/cart.py");
    s.marks_until("src/cart.py", |marks| marks.is_empty());
    let marks = s.marks_until("src/cart.py", answered);
    assert!(marks[0].message.starts_with("Tax is added"), "{marks:?}");
    s.stop();
}

/// 2026-12-04: the person deleted a question and the answer lackey put under it. The answer's
/// mark seemed to slide onto the code below and stay there, even after `:e`: the next look had
/// counted the deletion as a change to the untouched line after it, and Jev's verdict on that
/// line was kept as a region of its own. A deletion leaves nothing to triage, so the file's
/// marks go and none comes back, on the next look, the save, or when the file is opened again.
#[test]
fn deleting_a_question_and_its_answer_leaves_no_mark_on_the_code_after_them() {
    let diagnostics = "textDocument/publishDiagnostics";
    let project = TempProject::with(&[("src/cart.py", CART)]);
    let (s, _) = question_served(&project, StubResearcher::replying("Tax is added."));
    s.open("src/cart.py");
    s.settle(Duration::from_millis(100));
    s.type_text("src/cart.py", ASKED);
    state_holds(&project, &s, "regions.json", "why is the tax");
    s.save("src/cart.py");
    s.marks_until("src/cart.py", answered);
    s.run_action("src/cart.py", 2, "lackey: Put inline");
    s.settle(Duration::from_millis(300));
    assert!(s.text("src/cart.py").unwrap().contains("# Tax is added."));
    s.notifications(diagnostics);

    s.type_text("src/cart.py", CART);
    s.save("src/cart.py");
    let published = s.notifications(diagnostics);
    assert!(
        !published.is_empty(),
        "the look after the deletion published nothing"
    );
    assert!(
        published
            .iter()
            .all(|marks| marks["diagnostics"].as_array().unwrap().is_empty()),
        "{published:?}"
    );
    assert!(
        !project.state("regions.json").contains("return sum(cart)"),
        "{}",
        project.state("regions.json")
    );

    s.close("src/cart.py");
    s.open("src/cart.py");
    let reopened = s.notifications(diagnostics);
    assert!(
        reopened
            .iter()
            .all(|marks| marks["diagnostics"].as_array().unwrap().is_empty()),
        "{reopened:?}"
    );
    s.stop();
}

#[test]
fn a_dismissed_region_goes_and_a_label_is_a_line_of_the_corpus() {
    let project = TempProject::with(&[(FILE, BEFORE)]);
    let s = served(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::default()),
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.open(FILE);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| !marks.is_empty());
    s.run_action(FILE, 5, "lackey: this was a claim");
    assert_eq!(
        s.shown_message("lackey: labelled"),
        "lackey: labelled as claim"
    );
    s.run_action(FILE, 5, "lackey: Dismiss");
    state_holds(&project, &s, "labels.jsonl", r#""how":"dismiss""#);
    assert!(!s.titles(FILE, 5).contains(&"lackey: Dismiss".to_string()));
    let labels = project.state("labels.jsonl");
    assert_eq!(labels.lines().count(), 2, "{labels}");
    assert!(
        labels.contains(r#""person":"claim""#) && labels.contains(r#""how":"dismiss""#),
        "{labels}"
    );
    s.stop();
}

#[test]
fn an_untrusted_project_runs_nothing_and_says_so_once() {
    let project = TempProject::with(&[
        (FILE, BEFORE),
        (
            ".sorcerer/config.toml",
            "[model.providers.claude]\nrunner = \"/opt/claude\"\n",
        ),
    ]);
    let jev = Arc::new(StubJev::saying("claim", 0.91, 0.82));
    let s = served(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::default()),
            decider: Some(jev.clone()),
            researcher: None,
        },
    );
    s.open(FILE);
    s.type_text(FILE, &with_claim());
    assert_eq!(
        s.shown_message("lackey: this project"),
        "lackey: this project is not trusted; run \"lackey trust\" in it"
    );
    s.settle(Duration::from_millis(300));
    assert!(jev.asked.lock().unwrap().is_empty());
    s.stop();
}

#[test]
fn the_agents_final_text_and_a_ghost_reach_the_editor() {
    let project = TempProject::with(&[(FILE, BEFORE)]);
    let agent = Arc::new(ScriptedAgent::playing(vec![
        Step::Tool(
            "ghost",
            json!({ "file": FILE, "line": 2, "lines": ["    # a hint"] }),
        ),
        Step::Tool(
            "note",
            json!({ "title": "Late cancellations", "text": "Research: see docs." }),
        ),
        Step::Event(AgentEvent::Text {
            text: "thinking".into(),
            parent: None,
        }),
        Step::Finish(0.1),
    ]));
    let s = served(
        &project.root,
        Doubles {
            agent,
            decider: Some(Arc::new(
                StubJev::saying("instruction", 0.9, 0.9).placing(0.1),
            )),
            researcher: None,
        },
    );
    s.open(FILE);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| !marks.is_empty());
    s.run_action(FILE, 5, "lackey: do this");
    let ghost = s.notification("sorcerer/ghost");
    assert_eq!(
        (ghost["line"].clone(), ghost["lines"][0].clone()),
        (json!(1), json!("    # a hint"))
    );
    let note = s.notification("sorcerer/note");
    let note = note["uri"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .to_string();
    assert!(note.contains("-cancelling-less-than"), "{note}");
    let written =
        std::fs::read_to_string(project.root.join(".sorcerer/notes").join(&note)).unwrap();
    assert!(
        written.contains(
            "## Late cancellations\n\nResearch: see docs.\n\n\u{2014} lackey \u{b7} task t"
        ),
        "{written}"
    );
    s.shown_message("lackey: done");
    s.stop();
}

const COMMENTED: &str =
    "def handle(booking_id):\n    # refuse cancellations under two hours\n    delete(booking_id)\n";

/// A task asked in a comment whose agent writes the note `Late cancellations`, then ends.
fn noting_task(project: &TempProject, jev: StubJev) -> Served {
    let agent = Arc::new(ScriptedAgent::playing(vec![
        Step::Tool(
            "note",
            json!({ "title": "Late cancellations", "text": "Refused under two hours." }),
        ),
        Step::Finish(0.1),
    ]));
    let s = served(
        &project.root,
        Doubles {
            agent,
            decider: Some(Arc::new(jev)),
            researcher: None,
        },
    );
    s.open("src/cancel.py");
    s.settle(Duration::from_millis(100));
    s.type_text("src/cancel.py", COMMENTED);
    s.marks_until("src/cancel.py", |marks| !marks.is_empty());
    s.run_action("src/cancel.py", 2, "lackey: do this");
    s
}

#[test]
fn a_short_tasks_note_jev_places_inline_is_written_under_the_instruction() {
    let project = TempProject::with(&[(
        "src/cancel.py",
        "def handle(booking_id):\n    delete(booking_id)\n",
    )]);
    let s = noting_task(
        &project,
        StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
    );
    s.shown_message("lackey: done");
    let (asked, rest) = COMMENTED.split_at(COMMENTED.find("    delete").unwrap());
    let written_under = |text: &str| {
        text.strip_prefix(asked)
            .and_then(|under| under.strip_suffix(rest))
            .is_some_and(|under| {
                under.starts_with(
                    "    # Refused under two hours.\n    # \u{2014} lackey \u{b7} task t",
                ) && under.ends_with(" \u{b7} 2026-11-26\n")
            })
    };
    let deadline = Instant::now() + Duration::from_secs(20);
    while !s
        .text("src/cancel.py")
        .is_some_and(|text| written_under(&text))
    {
        assert!(Instant::now() < deadline, "{:?}", s.text("src/cancel.py"));
        s.settle(Duration::from_millis(50));
    }
    assert!(s.notifications("sorcerer/note").is_empty());
    s.stop();
}

#[test]
fn with_no_jev_a_tasks_note_waits_on_the_instruction_line_with_both_actions() {
    let project = TempProject::with(&[(
        "src/cancel.py",
        "def handle(booking_id):\n    delete(booking_id)\n",
    )]);
    let s = noting_task(&project, StubJev::saying("instruction", 0.9, 0.9));
    let marks = s.marks_until("src/cancel.py", |marks| {
        marks.iter().any(|mark| {
            mark.message
                .starts_with("lackey said more: Refused under two hours.")
        })
    });
    let waiting = marks
        .iter()
        .find(|mark| mark.message.starts_with("lackey said more"))
        .unwrap();
    assert_eq!(waiting.range.start.line, 1);
    assert!(
        s.notifications("sorcerer/note").is_empty(),
        "nothing placed (R6)"
    );
    let titles = s.titles("src/cancel.py", 2);
    assert!(
        titles.iter().any(|t| t == "lackey: Put inline"),
        "{titles:?}"
    );
    s.run_action("src/cancel.py", 2, "lackey: Move to a note");
    let note = s.notification("sorcerer/note");
    assert!(
        note["uri"]
            .as_str()
            .unwrap()
            .ends_with("-refuse-cancellations-under-two-hours.md"),
        "{note}"
    );
    s.marks_until("src/cancel.py", |marks| {
        marks
            .iter()
            .all(|mark| !mark.message.starts_with("lackey said more"))
    });
    s.stop();
}

#[test]
fn a_tasks_reply_jev_placed_is_moved_and_dismissed_like_an_answer() {
    let project = TempProject::with(&[(
        "src/cancel.py",
        "def handle(booking_id):\n    delete(booking_id)\n",
    )]);
    let s = noting_task(
        &project,
        StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
    );
    s.shown_message("lackey: done");
    let written =
        |text: &str| text.contains("    # Refused under two hours.\n    # \u{2014} lackey");
    let cancel_becomes = |wanted: &dyn Fn(&str) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !s.text("src/cancel.py").is_some_and(|text| wanted(&text)) {
            assert!(Instant::now() < deadline, "{:?}", s.text("src/cancel.py"));
            s.settle(Duration::from_millis(50));
        }
    };
    cancel_becomes(&written);
    let marks = s.marks_until("src/cancel.py", |marks| {
        marks.iter().any(|mark| mark.message == "said below")
    });
    let said = marks
        .iter()
        .find(|mark| mark.message == "said below")
        .unwrap();
    assert_eq!(said.range.start.line, 1, "on the instruction's line");
    let titles = s.titles("src/cancel.py", 2);
    assert!(
        !titles.iter().any(|t| t == "lackey: Put inline"),
        "it is inline already: {titles:?}"
    );
    s.run_action("src/cancel.py", 2, "lackey: Move to a note");
    cancel_becomes(&|text| text == COMMENTED);
    let note = s.notification("sorcerer/note");
    assert!(
        note["uri"]
            .as_str()
            .unwrap()
            .ends_with("-refuse-cancellations-under-two-hours.md"),
        "{note}"
    );
    state_holds(&project, &s, "labels.jsonl", "\"move-to-note\"");
    let label: serde_json::Value =
        serde_json::from_str(project.state("labels.jsonl").lines().next().unwrap()).unwrap();
    assert_eq!(label["placement"]["reply"], "Refused under two hours.");
    assert!((label["placement"]["jev_inline"].as_f64().unwrap() - 0.9).abs() < 1e-9);
    s.marks_until("src/cancel.py", |marks| {
        marks
            .iter()
            .any(|mark| mark.message.starts_with("said in t"))
    });
    s.run_action("src/cancel.py", 2, "lackey: Put inline");
    cancel_becomes(&written);
    state_holds(&project, &s, "labels.jsonl", "\"put-inline\"");
    s.run_action("src/cancel.py", 2, "lackey: Dismiss what lackey said");
    cancel_becomes(&|text| text == COMMENTED);
    s.marks_until("src/cancel.py", |marks| {
        marks.iter().all(|mark| !mark.message.starts_with("said"))
    });
    s.stop();
}

#[test]
fn a_tasks_reply_is_added_in_its_notes_buffer_when_the_person_typed_there_unsaved() {
    let project = TempProject::with(&[(
        "src/cancel.py",
        "def handle(booking_id):\n    delete(booking_id)\n",
    )]);
    let agent = Arc::new(ScriptedAgent::playing(vec![
        Step::Tool(
            "note",
            json!({ "title": "Late cancellations", "text": "Refused under two hours." }),
        ),
        Step::Tool(
            "note",
            json!({ "title": "Refunds", "text": "Refunded in full." }),
        ),
        Step::Finish(0.1),
    ]));
    let s = served(
        &project.root,
        Doubles {
            agent,
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.open("src/cancel.py");
    s.settle(Duration::from_millis(100));
    s.type_text("src/cancel.py", COMMENTED);
    s.marks_until("src/cancel.py", |marks| !marks.is_empty());
    s.run_action("src/cancel.py", 2, "lackey: do this");
    s.shown_message("lackey: done");
    let waiting = |marks: &[lsp_types::Diagnostic]| {
        marks
            .iter()
            .filter(|mark| mark.message.starts_with("lackey said more"))
            .count()
    };
    s.marks_until("src/cancel.py", |marks| waiting(marks) == 2);
    s.run_action("src/cancel.py", 2, "lackey: Move to a note");
    let uri = s.notification("sorcerer/note")["uri"]
        .as_str()
        .unwrap()
        .to_string();
    let note = &uri[uri.find(".sorcerer/notes/").unwrap()..];
    s.marks_until("src/cancel.py", |marks| waiting(marks) == 1);
    s.open(note);
    let saved = s.text(note).unwrap();
    assert!(saved.ends_with("2026-11-26\n"), "{saved}");
    let typed = format!("{saved}\nMy own words, not saved.\n");
    s.type_text(note, &typed);
    s.settle(Duration::from_millis(100));
    s.run_action("src/cancel.py", 2, "lackey: Move to a note");
    let deadline = Instant::now() + Duration::from_secs(20);
    let added = |text: &str| {
        text.strip_prefix(typed.as_str()).is_some_and(|under| {
            under.starts_with("\n## Refunds\n\nRefunded in full.\n\n\u{2014} lackey")
        })
    };
    while !s.text(note).is_some_and(|text| added(&text)) {
        assert!(Instant::now() < deadline, "{:?}", s.text(note));
        s.settle(Duration::from_millis(50));
    }
    assert_eq!(
        std::fs::read_to_string(project.root.join(note)).unwrap(),
        saved,
        "the file behind the unsaved buffer is left alone"
    );
    s.stop();
}

#[test]
fn a_fenced_file_open_in_the_editor_never_reaches_the_agent() {
    const JOURNAL: &str = ".sorcerer/state/lackey/tasks/t0/journal.md";
    let project = TempProject::with(&[
        (FILE, BEFORE),
        (".env", "STRIPE_KEY=\n"),
        ("docs/plans/launch.md", "# Launch\n"),
        (JOURNAL, "# an old task\n"),
        (
            ".sorcerer/config.toml",
            "[model]\nnot_evidence = [\"docs/plans\"]\n",
        ),
    ]);
    let agent = Arc::new(ScriptedAgent::playing(vec![
        Step::Tool(
            "ask",
            json!({ "question": "Which?", "options": ["this one", "that one"] }),
        ),
        Step::Hook,
        Step::Finish(0.1),
    ]));
    let s = served(
        &project.root,
        Doubles {
            agent: agent.clone(),
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    for file in [FILE, ".env", "docs/plans/launch.md", JOURNAL] {
        s.open(file);
    }
    s.settle(Duration::from_millis(100));
    // unsaved before the task: these would be in the first message
    s.type_text(".env", "STRIPE_KEY=sk_live_before\n");
    s.type_text("docs/plans/launch.md", "# Launch\nsecret plan before\n");
    s.type_text(JOURNAL, "# an old task\njournal line before\n");
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| !marks.is_empty());
    s.run_action(FILE, 5, "lackey: do this");

    // during the task, after its first look: these would be in the hook's diff
    s.shown_message("lackey asks (");
    s.type_text(".env", "STRIPE_KEY=sk_live_during\n");
    s.type_text("docs/plans/launch.md", "# Launch\nsecret plan during\n");
    s.type_text(JOURNAL, "# an old task\njournal line during\n");
    s.type_text(FILE, &format!("{}# the person's edit\n", with_claim()));
    s.settle(Duration::from_millis(100));
    s.run_action(FILE, 5, "lackey: answer \"this one\"");
    s.shown_message("lackey: done");

    let prompt = agent.requests.lock().unwrap()[0].prompt.clone();
    let hook = agent.replies()[1].text.clone();
    assert!(hook.contains("the person's edit"), "{hook}");
    for said in [&prompt, &hook] {
        for secret in ["sk_live", "secret plan", "journal line"] {
            assert!(!said.contains(secret), "{secret} in {said}");
        }
    }
    s.stop();
}

#[test]
fn a_write_over_unsaved_edits_the_agent_has_not_seen_is_refused_and_an_edit_of_them_lands() {
    let renamed = with_claim().replace("booking_id", "booking_ref");
    let from_disk = AFTER.to_string();
    let rebased = AFTER.replace("booking_id", "booking_ref");
    let agent = Arc::new(ScriptedAgent::playing(vec![
        read_whole(FILE),
        Step::Tool("write_file", json!({ "path": FILE, "text": from_disk })),
        Step::Tool(
            "edit_file",
            json!({
                "path": FILE,
                "old": "        self.bookings.delete(booking_ref)\n",
                "new": "        if self.clock.too_late(booking_ref):\n            raise TooLateToCancel()\n        self.bookings.delete(booking_ref)\n",
            }),
        ),
        Step::Finish(0.2),
    ]));
    let project = TempProject::with(&[(FILE, BEFORE)]);
    let s = served(
        &project.root,
        Doubles {
            agent: agent.clone(),
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.open(FILE);
    s.settle(Duration::from_millis(100));
    // the person renames, unsaved, and writes the instruction: the disk still says booking_id
    s.type_text(FILE, &renamed);
    s.marks_until(FILE, |marks| !marks.is_empty());
    s.run_action(FILE, 5, "lackey: do this");
    s.shown_message("lackey: done");
    let replies = agent.replies();
    assert!(replies[1].is_error, "{}", replies[1].text);
    assert!(
        replies[1]
            .text
            .ends_with(&format!("Its text now:\n{renamed}")),
        "{}",
        replies[1].text
    );
    assert_eq!(
        replies[2].text,
        format!("written: {FILE} (in the editor, unsaved)")
    );
    assert_eq!(s.text(FILE).as_deref(), Some(rebased.as_str()));
    s.stop();
}

/// A file that is not UTF-8 text is not "no such file": in the editor too, a write or an edit of
/// it is refused, and its bytes stay as they were.
#[test]
fn in_the_editor_a_file_that_is_not_text_is_never_written() {
    const LATIN1: &[u8] = b"caf\xe9 = 1\n";
    let agent = Arc::new(ScriptedAgent::playing(vec![
        Step::Tool(
            "write_file",
            json!({ "path": "src/menu.py", "text": "PLACEHOLDER" }),
        ),
        Step::Tool(
            "edit_file",
            json!({ "path": "src/menu.py", "old": "caf", "new": "bar" }),
        ),
        Step::Finish(0.2),
    ]));
    let project = TempProject::with(&[(FILE, BEFORE)]);
    std::fs::write(project.root.join("src/menu.py"), LATIN1).unwrap();
    let s = served(
        &project.root,
        Doubles {
            agent: agent.clone(),
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.open(FILE);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| !marks.is_empty());
    s.run_action(FILE, 5, "lackey: do this");
    s.shown_message("lackey: done");
    for reply in agent.replies() {
        assert!(reply.is_error, "{reply:?}");
        assert!(
            reply.text.starts_with(
                "refused: src/menu.py: lackey changes only files it can read as UTF-8 text"
            ),
            "{}",
            reply.text
        );
    }
    assert_eq!(
        std::fs::read(project.root.join("src/menu.py")).unwrap(),
        LATIN1
    );
    s.stop();
}

/// A file of CRLF lines open in the editor: a multi-line `edit_file` copied from `Read` (which
/// shows LF) is found, and the buffer keeps its CRLF.
#[test]
fn in_the_editor_a_crlf_file_is_edited_in_its_own_line_endings() {
    const OTHER: &str = "src/crlf.py";
    const OTHER_TEXT: &str = "def a():\r\n    one()\r\n    two()\r\n";
    let agent = Arc::new(ScriptedAgent::playing(vec![
        Step::Tool(
            "edit_file",
            json!({ "path": OTHER, "old": "    one()\n    two()\n", "new": "    one()\n    three()\n    two()\n" }),
        ),
        Step::Finish(0.2),
    ]));
    let project = TempProject::with(&[(FILE, BEFORE), (OTHER, OTHER_TEXT)]);
    let s = served(
        &project.root,
        Doubles {
            agent: agent.clone(),
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.open(FILE);
    s.open(OTHER);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| !marks.is_empty());
    s.run_action(FILE, 5, "lackey: do this");
    s.shown_message("lackey: done");
    assert_eq!(
        agent.replies()[0].text,
        format!("written: {OTHER} (in the editor, unsaved)")
    );
    assert_eq!(
        s.text(OTHER).as_deref(),
        Some("def a():\r\n    one()\r\n    three()\r\n    two()\r\n")
    );
    s.stop();
}

/// Bug #16 in the editor: a `write_file` over an open file the agent never read is refused with
/// the buffer's text and leaves the buffer alone; an `edit_file` of one line of it lands in the
/// buffer as one undoable change.
#[test]
fn in_the_editor_a_write_over_an_unread_file_is_refused_and_an_edit_lands() {
    const OTHER: &str = "src/booking.py";
    const OTHER_TEXT: &str = "class Booking:\n    slot = None\n    paid = False\n";
    let agent = Arc::new(ScriptedAgent::playing(vec![
        Step::Tool(
            "write_file",
            json!({ "path": OTHER, "text": "PLACEHOLDER" }),
        ),
        Step::Tool(
            "edit_file",
            json!({ "path": OTHER, "old": "    paid = False\n", "new": "    paid = True\n" }),
        ),
        Step::Finish(0.2),
    ]));
    let project = TempProject::with(&[(FILE, BEFORE), (OTHER, OTHER_TEXT)]);
    let s = served(
        &project.root,
        Doubles {
            agent: agent.clone(),
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.open(FILE);
    s.open(OTHER);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| !marks.is_empty());
    s.run_action(FILE, 5, "lackey: do this");
    s.shown_message("lackey: done");
    let replies = agent.replies();
    assert!(replies[0].is_error, "{}", replies[0].text);
    assert!(
        replies[0]
            .text
            .ends_with(&format!("Its text now:\n{OTHER_TEXT}")),
        "{}",
        replies[0].text
    );
    assert_eq!(
        replies[1].text,
        format!("written: {OTHER} (in the editor, unsaved)")
    );
    assert_eq!(
        s.text(OTHER).as_deref(),
        Some(OTHER_TEXT.replace("paid = False", "paid = True").as_str())
    );
    assert_eq!(project.read(OTHER), OTHER_TEXT, "lackey never saves");
    s.stop();
}

#[test]
fn two_do_this_at_once_start_one_task_and_it_can_be_stopped() {
    let project = TempProject::with(&[(FILE, BEFORE)]);
    let agent = Arc::new(ScriptedAgent::playing(vec![Step::Hang]));
    let s = served(
        &project.root,
        Doubles {
            agent: agent.clone(),
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.open(FILE);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| !marks.is_empty());
    let actions = s.actions(FILE, 5);
    let command = actions
        .iter()
        .find(|action| {
            action["title"]
                .as_str()
                .unwrap()
                .starts_with("lackey: do this")
        })
        .unwrap()["command"]
        .clone();
    let params = json!({ "command": command["command"], "arguments": command["arguments"] });
    let ids: Vec<i32> = (0..4)
        .map(|_| s.request("workspace/executeCommand", params.clone()))
        .collect();
    for id in ids {
        s.response(id);
    }
    s.shown_message("lackey: a task is running");
    s.settle(Duration::from_millis(300));
    assert_eq!(agent.requests.lock().unwrap().len(), 1);
    s.run_action(FILE, 5, "lackey: Stop this task");
    let ended = s.shown_message("lackey: stopped");
    assert!(ended.starts_with("lackey: stopped"), "{ended}");
    s.stop();
}

/// 2026-12-03: the journal could be opened only once the task was over, so a task that looked
/// dead could not be read. *Show journal* is offered while it runs, with what the agent said.
#[test]
fn the_journal_can_be_opened_while_the_task_runs() {
    let project = TempProject::with(&[(FILE, BEFORE)]);
    let agent = Arc::new(ScriptedAgent::playing(vec![
        Step::Event(AgentEvent::Text {
            text: "Reading the booking first.".into(),
            parent: None,
        }),
        Step::Hang,
    ]));
    let s = served(
        &project.root,
        Doubles {
            agent,
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.open(FILE);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| !marks.is_empty());
    s.run_action(FILE, 5, "lackey: do this");
    task_runs(&s);
    let titles = s.titles(FILE, 5);
    assert!(
        titles.contains(&"lackey: Show journal".to_string()),
        "{titles:?}"
    );
    s.run_action(FILE, 5, "lackey: Show journal");
    let shown = s.shown_document();
    let journal = sorcerer_lsp::path_of(&shown.parse().unwrap()).unwrap();
    file_becomes(&s, &journal, |text| {
        text.contains("## said\n\nReading the booking first.")
    });
    s.run_action(FILE, 5, "lackey: Stop this task");
    s.shown_message("lackey: stopped");
    s.stop();
}

/// 2026-12-03: lackey never saves, so a task that wrote 16 files left 16 unsaved ones the person
/// did not know of. The done message counts them.
#[test]
fn the_done_message_counts_the_files_not_saved() {
    const TEST_FILE: &str = "src/cancel_booking__test.py";
    const TEST_BEFORE: &str = "def test_nothing():\n    pass\n";
    const TEST_AFTER: &str =
        "def test_nothing():\n    pass\n\n\ndef test_too_late():\n    assert True\n";
    let project = TempProject::with(&[(FILE, BEFORE), (TEST_FILE, TEST_BEFORE)]);
    let agent = Arc::new(ScriptedAgent::playing(vec![
        read_whole(TEST_FILE),
        Step::Tool(
            "write_file",
            json!({ "path": TEST_FILE, "text": TEST_AFTER }),
        ),
        edit_to_after(),
        Step::Finish(0.1),
    ]));
    let s = served(
        &project.root,
        Doubles {
            agent,
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.open(FILE);
    s.open(TEST_FILE);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| {
        marks.iter().any(|m| m.message.starts_with("I can do this"))
    });
    s.run_action(FILE, 5, "lackey: do this");
    let done = s.shown_message("lackey: done");
    assert!(
        done.contains(" \u{b7} 2 files, 2 not saved \u{b7} "),
        "{done}"
    );
    s.stop();
}

fn rename_plan(done: usize) -> Step {
    let steps = (0..16)
        .map(|i| PlanStep {
            text: format!("rename in m{i}.py"),
            state: match i {
                i if i < done => StepState::Done,
                i if i == done => StepState::Doing,
                _ => StepState::Waiting,
            },
        })
        .collect();
    Step::Event(AgentEvent::Plan { steps })
}

/// 2026-12-03: a 16-file rename looked dead. The instruction line says how far it is, from the
/// first step to the last, and stays on the line where it was asked.
#[test]
fn a_sixteen_file_task_counts_its_files_on_the_instruction_line() {
    let modules: Vec<String> = (0..16).map(|i| format!("src/m{i}.py")).collect();
    let mut files: Vec<(&str, &str)> = vec![(FILE, BEFORE)];
    files.extend(modules.iter().map(|path| (path.as_str(), "order = 1\n")));
    let project = TempProject::with(&files);
    let mut script = vec![rename_plan(0)];
    for (i, path) in modules.iter().enumerate() {
        script.push(read_whole(path));
        script.push(tool_use("mcp__lackey__write_file", json!({ "path": path })));
        script.push(Step::Tool(
            "write_file",
            json!({ "path": path, "text": "purchase = 1\n" }),
        ));
        script.push(rename_plan(i + 1));
    }
    script.push(Step::Finish(0.5));
    let s = served(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::playing(script)),
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.open(FILE);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| !marks.is_empty());
    s.run_action(FILE, 5, "lackey: do this");
    let done = s.shown_message("lackey: done");
    assert!(
        done.contains(" \u{b7} 16 files, 16 not saved \u{b7} "),
        "{done}"
    );
    let sent = s.notifications("sorcerer/working");
    let home_texts: Vec<String> = sent
        .iter()
        .filter_map(|params| {
            let units = params["units"].as_array().unwrap();
            let home = units
                .iter()
                .find(|unit| unit["uri"] == s.uri(FILE).as_str())?;
            assert_eq!(home["line"], 4, "{params}");
            Some(home["text"].as_str().unwrap().to_string())
        })
        .collect();
    for wanted in [
        "0 of 16 \u{b7}",
        "5 of 16 \u{b7} writing m4.py",
        "16 of 16 \u{b7}",
    ] {
        assert!(
            home_texts.iter().any(|text| text.contains(wanted)),
            "{wanted} in {home_texts:?}"
        );
    }
    s.stop();
}

/// S9: an editor that answers the picker with an error gets a command's permission question as
/// choices on the instruction's line, and a question of several lines shows its first line
/// there, the rest in the mark's hover text.
#[test]
fn an_editor_with_no_picker_is_asked_a_permission_on_the_instructions_line() {
    let script = "cat > notes.txt <<EOF\nlate cancellations\nEOF";
    let project = TempProject::with(&[(FILE, BEFORE)]);
    let agent = Arc::new(ScriptedAgent::playing(vec![
        Step::Bash(script),
        Step::Finish(0.1),
    ]));
    let s = served(
        &project.root,
        Doubles {
            agent: agent.clone(),
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.no_picker.set(true);
    s.open(FILE);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| !marks.is_empty());
    s.run_action(FILE, 5, "lackey: do this");
    let said = s.shown_message("lackey asks: lackey wants to run: cat > notes.txt <<EOF …");
    assert!(said.ends_with(&format!("(choices on {FILE}:5)")), "{said}");
    let is_ask = |mark: &lsp_types::Diagnostic| {
        mark.code == Some(lsp_types::NumberOrString::String("ask".into()))
    };
    let marks = s.marks_until(FILE, |marks| marks.iter().any(is_ask));
    let ask = marks.iter().find(|mark| is_ask(mark)).unwrap();
    assert_eq!(
        ask.message,
        "lackey asks: lackey wants to run: cat > notes.txt <<EOF …\nlate cancellations\nEOF"
    );
    s.run_action(FILE, 5, "lackey: Allow once");
    s.shown_message("lackey: done");
    let allowed: serde_json::Value = serde_json::from_str(&agent.replies()[0].text).unwrap();
    assert_eq!(allowed["behavior"], "allow", "{allowed}");
    s.stop();
}

/// The units of each `sorcerer/working` sent so far: (line from 0, text).
fn working_sent(s: &Served) -> Vec<Vec<(u64, String)>> {
    s.notifications("sorcerer/working")
        .iter()
        .map(|params| {
            params["units"]
                .as_array()
                .unwrap()
                .iter()
                .map(|unit| {
                    (
                        unit["line"].as_u64().unwrap(),
                        unit["text"].as_str().unwrap().to_string(),
                    )
                })
                .collect()
        })
        .collect()
}

fn question_served(
    project: &TempProject,
    researcher: StubResearcher,
) -> (Served, Arc<StubResearcher>) {
    let researcher = Arc::new(researcher);
    let s = served(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::default()),
            decider: Some(Arc::new(StubJev::saying("question", 0.95, 0.9))),
            researcher: Some(researcher.clone()),
        },
    );
    (s, researcher)
}

const CART: &str = "def total(cart):\n    return sum(cart)\n";
const ASKED: &str = "def total(cart):\n    # why is the tax not in here?\n    return sum(cart)\n";

/// 2026-11-27: the person saved a question and a note window opened 15 s later with no sign that
/// anything ran. Now its line says `researching…` from the start of the call to its end, and the
/// status line says what is researched. Since R4 (2026-12-03) a long answer Jev places in a note
/// opens beside the code by itself, and its line says where it is.
#[test]
fn a_question_being_researched_says_so_on_its_line_and_a_long_answer_opens_beside_by_itself() {
    let project = TempProject::with(&[("src/cart.py", CART)]);
    let (s, _) = placing_served(
        &project,
        Some(0.1),
        StubResearcher::replying("LONG: Tax is added at checkout (src/cart.py:1). Then more.")
            .taking(Duration::from_millis(400)),
    );
    s.open("src/cart.py");
    s.settle(Duration::from_millis(100));
    s.type_text("src/cart.py", ASKED);
    state_holds(&project, &s, "regions.json", "why is the tax");
    s.save("src/cart.py");
    let marks = s.marks_until("src/cart.py", answered);
    assert!(
        marks[0].message.starts_with(
            "answered in 2026-11-26-why-is-the-tax-not-in-here.md \u{b7} <leader>mo opens it"
        ),
        "{}",
        marks[0].message
    );
    assert_eq!(
        working_sent(&s),
        vec![
            vec![(1, "\u{27f3} lackey: researching\u{2026}".to_string())],
            vec![]
        ]
    );
    let progress: Vec<String> = s
        .notifications("$/progress")
        .iter()
        .filter_map(|p| p["value"]["title"].as_str().map(str::to_string))
        .collect();
    assert_eq!(progress, vec!["lackey"]);
    let note = s.notification("sorcerer/note");
    assert!(
        note["uri"]
            .as_str()
            .unwrap()
            .ends_with("2026-11-26-why-is-the-tax-not-in-here.md"),
        "{note}"
    );
    s.stop();
}

/// 2026-12-04: the person added a question as the last line of a function's doc comment, saved,
/// and saw no `researching…` mark: the mark went on the comment block's first line, six lines
/// above the question (and, that line being 96 characters long, past the window's edge). The
/// mark belongs on the line the person wrote.
#[test]
fn a_question_at_the_end_of_a_comment_block_says_researching_on_its_own_line() {
    let documented = "# Adds up the cart.\n# Tax is not counted here.\n# Rounds to cents.\ndef total(cart):\n    return sum(cart)\n";
    let asked = "# Adds up the cart.\n# Tax is not counted here.\n# Rounds to cents.\n# why is the tax not in here?\ndef total(cart):\n    return sum(cart)\n";
    let project = TempProject::with(&[("src/cart.py", documented)]);
    let (s, _) = question_served(
        &project,
        StubResearcher::replying("Tax is added at checkout.").taking(Duration::from_millis(200)),
    );
    s.open("src/cart.py");
    s.settle(Duration::from_millis(100));
    s.type_text("src/cart.py", asked);
    state_holds(&project, &s, "regions.json", "why is the tax");
    s.save("src/cart.py");
    s.marks_until("src/cart.py", answered);
    assert!(working_cleared(&s), "the question's line was never cleared");
    assert_eq!(
        working_sent(&s).first(),
        Some(&vec![(
            3,
            "\u{27f3} lackey: researching\u{2026}".to_string()
        )]),
        "the mark is on the question's line (3, from 0), not the block's first (0)"
    );
    s.stop();
}

/// 2026-11-27: an answer failed and showed nothing; the region was never asked again. Now the
/// failure is on the line with why, and the next save asks again.
#[test]
fn a_failed_answer_says_why_on_its_line_and_the_next_save_asks_again() {
    let project = TempProject::with(&[("src/cart.py", CART)]);
    let (s, researcher) = question_served(
        &project,
        StubResearcher::replying("Tax is added at checkout (src/cart.py:1).")
            .failing(1, "Reached maximum budget ($0.25) (error_max_budget_usd)"),
    );
    s.open("src/cart.py");
    s.settle(Duration::from_millis(100));
    s.type_text("src/cart.py", ASKED);
    state_holds(&project, &s, "regions.json", "why is the tax");
    s.save("src/cart.py");
    let marks = s.marks_until("src/cart.py", answered);
    assert!(
        marks[0].message.starts_with(
            "could not answer: claude: Reached maximum budget ($0.25) (error_max_budget_usd) · save to ask again"
        ),
        "{}",
        marks[0].message
    );
    s.save("src/cart.py");
    let marks = s.marks_until("src/cart.py", |marks| {
        marks
            .iter()
            .any(|mark| mark.message.starts_with("Tax is added"))
    });
    assert_eq!(marks.len(), 1);
    assert_eq!(researcher.prompts.lock().unwrap().len(), 2);
    s.stop();
}

/// 2026-11-27: the person edited and saved again while the first answer ran, and two research
/// calls ran at once. A question already being researched is not researched again.
#[test]
fn a_second_save_while_a_question_is_researched_does_not_research_it_again() {
    let project = TempProject::with(&[("src/cart.py", CART)]);
    let (s, researcher) = question_served(
        &project,
        StubResearcher::replying("Tax is added at checkout (src/cart.py:1).")
            .taking(Duration::from_millis(600)),
    );
    s.open("src/cart.py");
    s.settle(Duration::from_millis(100));
    s.type_text("src/cart.py", ASKED);
    state_holds(&project, &s, "regions.json", "why is the tax");
    s.save("src/cart.py");
    s.settle(Duration::from_millis(150));
    s.save("src/cart.py");
    s.marks_until("src/cart.py", answered);
    s.settle(Duration::from_millis(900));
    assert_eq!(researcher.prompts.lock().unwrap().len(), 1);
    s.stop();
}

/// 2026-11-27: a task's line said nothing until its first write (20 s of reading and asking).
/// It says it is working from the moment the task starts, then what the agent does with the
/// spend and the clock; the title is the status line's, the line already shows what was asked.
#[test]
fn a_tasks_line_shows_working_from_the_start() {
    let text = "# Notes\n\n## Example\n";
    let asked = "# Notes\n\n## Example\n\nFill this in\n";
    let project = TempProject::with(&[("NOTES.md", text)]);
    let s = served(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::playing(vec![
                tool_use("Read", json!({ "file_path": "NOTES.md" })),
                Step::Finish(0.05),
            ])),
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.open("NOTES.md");
    s.settle(Duration::from_millis(100));
    s.type_text("NOTES.md", asked);
    state_holds(&project, &s, "regions.json", "Fill this in");
    s.settle(Duration::from_millis(200));
    s.run_action("NOTES.md", 5, "lackey: do this");
    s.shown_message("lackey: done");
    assert!(working_cleared(&s), "the task's line was never cleared");
    let working = working_sent(&s);
    assert_eq!(
        working.first(),
        Some(&vec![(4, "\u{27f3} lackey: working\u{2026}".to_string())]),
        "{working:?}"
    );
    let reading = "\u{27f3} lackey: reading NOTES.md \u{b7} $0.00 \u{b7} 0s";
    assert!(
        working.contains(&vec![(4, reading.to_string())]),
        "{working:?}"
    );
    assert!(
        !working.contains(&vec![]),
        "cleared once, at the end: {working:?}"
    );
    s.stop();
}

/// 2026-12-04: the twin of the question at the end of a comment block. An instruction added as
/// the last line of a comment block says `working…` on its own line, not on the block's first.
#[test]
fn an_instruction_at_the_end_of_a_comment_block_says_working_on_its_own_line() {
    let documented = "# Adds up the cart.\n# Tax is not counted here.\n# Rounds to cents.\ndef total(cart):\n    return sum(cart)\n";
    let asked = "# Adds up the cart.\n# Tax is not counted here.\n# Rounds to cents.\n# Add the tax here\ndef total(cart):\n    return sum(cart)\n";
    let project = TempProject::with(&[("src/cart.py", documented)]);
    let s = served(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::playing(vec![Step::Finish(0.05)])),
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.open("src/cart.py");
    s.settle(Duration::from_millis(100));
    s.type_text("src/cart.py", asked);
    state_holds(&project, &s, "regions.json", "Add the tax here");
    s.settle(Duration::from_millis(200));
    s.run_action("src/cart.py", 4, "lackey: do this");
    s.shown_message("lackey: done");
    assert!(working_cleared(&s), "the task's line was never cleared");
    let working = working_sent(&s);
    assert_eq!(
        working.first(),
        Some(&vec![(3, "\u{27f3} lackey: working\u{2026}".to_string())]),
        "the mark is on the instruction's line (3, from 0), not the block's first (0): {working:?}"
    );
    s.stop();
}

/// Whether the editor was told to clear the task's line (a `sorcerer/working` with no lines),
/// waiting for it: the done message can reach the editor first, so a test that reads the lines
/// as soon as it sees "done" can miss the clear on a slow machine.
fn working_cleared(s: &Served) -> bool {
    s.wait_for(support::WAIT, |message| {
        matches!(message, lsp_server::Message::Notification(note)
            if note.method == "sorcerer/working"
                && note.params["units"].as_array().is_some_and(|units| units.is_empty()))
    })
    .is_some()
}

/// 2026-12-03 review: once the mark stayed home, it stayed at a line number: lines added above
/// the instruction, by the task's own write or by the person mid-task, left it on another line.
/// Both marks follow every change the editor reports.
#[test]
fn the_marks_move_with_lines_added_above_them_while_the_task_runs() {
    let written = format!("import clock\n\n{}", with_claim());
    // the file is saved before the task (below), so the agent's whole read is the buffer: the
    // first write lands, and the second is over the agent's own write
    let agent = Arc::new(ScriptedAgent::playing(vec![
        read_whole(FILE),
        Step::Tool("write_file", json!({ "path": FILE, "text": written })),
        Step::Tool("write_file", json!({ "path": FILE, "text": written })),
        Step::Hang,
    ]));
    let project = TempProject::with(&[(FILE, BEFORE)]);
    let s = served(
        &project.root,
        Doubles {
            agent,
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.open(FILE);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| {
        marks.iter().any(|m| m.message.starts_with("I can do this"))
    });
    // saved, so the agent's read of the disk is the buffer it writes over
    s.save(FILE);
    s.settle(Duration::from_millis(300));
    s.run_action(FILE, 5, "lackey: do this");
    let writing = "\u{27f3} lackey: writing\u{2026}";
    let lines_of = |sent: Vec<Vec<(u64, String)>>| -> Vec<u64> {
        let last = sent.last().cloned().unwrap_or_default();
        assert!(
            last.len() == 2 && last[1].1 == writing,
            "the home and the written place: {sent:?}"
        );
        last.iter().map(|(line, _)| *line).collect()
    };
    // the task wrote two lines above the instruction (line 5, 4 from 0) and its first change
    // is line 1
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut sent = working_sent(&s);
    while sent.last().is_none_or(|units| units.len() < 2) && Instant::now() < deadline {
        sent.extend(working_sent(&s));
    }
    assert_eq!(lines_of(sent), [6, 0]);
    // the person adds a line at the top while the task runs
    let typed = format!("# keep the old name in the API\n{}", s.text(FILE).unwrap());
    s.type_text(FILE, &typed);
    s.settle(Duration::from_millis(300));
    assert_eq!(lines_of(working_sent(&s)), [7, 1]);
    s.run_action(FILE, 1, "lackey: Stop this task");
    s.shown_message("lackey: stopped");
    s.stop();
}

/// 2026-12-03: the mark left the instruction line after the task's first write, so a task that
/// writes sixteen files looked dead from the line where it was asked. The line stays; a second
/// mark shows where the write landed.
#[test]
fn the_instruction_line_keeps_its_mark_while_another_file_is_written() {
    const TEST_FILE: &str = "src/cancel_booking__test.py";
    const TEST_BEFORE: &str = "def test_nothing():\n    pass\n";
    const TEST_AFTER: &str =
        "def test_nothing():\n    pass\n\n\ndef test_too_late():\n    assert True\n";
    let project = TempProject::with(&[(FILE, BEFORE), (TEST_FILE, TEST_BEFORE)]);
    let agent = Arc::new(ScriptedAgent::playing(vec![
        read_whole(TEST_FILE),
        Step::Tool(
            "write_file",
            json!({ "path": TEST_FILE, "text": TEST_AFTER }),
        ),
        tool_use("Read", json!({ "file_path": FILE })),
        Step::Sleep(300),
        Step::Finish(0.1),
    ]));
    let s = served(
        &project.root,
        Doubles {
            agent,
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.open(FILE);
    s.open(TEST_FILE);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| {
        marks.iter().any(|m| m.message.starts_with("I can do this"))
    });
    s.run_action(FILE, 5, "lackey: do this");
    s.shown_message("lackey: done");
    let sent = s.notifications("sorcerer/working");
    let units_of = |params: &serde_json::Value| -> Vec<(String, u64, String)> {
        params["units"]
            .as_array()
            .unwrap()
            .iter()
            .map(|unit| {
                (
                    unit["uri"].as_str().unwrap().to_string(),
                    unit["line"].as_u64().unwrap(),
                    unit["text"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    };
    let writing = "\u{27f3} lackey: writing\u{2026}".to_string();
    let while_written: Vec<_> = sent
        .iter()
        .map(units_of)
        .filter(|units| units.iter().any(|(_, _, text)| *text == writing))
        .collect();
    assert!(!while_written.is_empty(), "{sent:?}");
    for units in &while_written {
        assert_eq!(units.len(), 2, "{units:?}");
        let (home, at) = (&units[0], &units[1]);
        assert_eq!((home.0.as_str(), home.1), (s.uri(FILE).as_str(), 4));
        assert!(home.2.starts_with("\u{27f3} lackey: "), "{units:?}");
        assert_ne!(home.2, writing, "{units:?}");
        assert_eq!(at.0, s.uri(TEST_FILE), "{units:?}");
    }
    // the home line goes on saying what the agent does after the write
    let last_with_two = sent
        .iter()
        .map(units_of)
        .rfind(|units| units.len() == 2)
        .unwrap();
    assert!(last_with_two[0].2.contains("reading"), "{last_with_two:?}");
    assert_eq!(units_of(sent.last().unwrap()), vec![]);
    s.stop();
}

/// lackey-notes-workable: a note is a file like any other. The person wrote a plan's heading
/// and an instruction in a note under the old fenced place and got nothing; in `.sorcerer/notes/`
/// it is offered.
#[test]
fn an_instruction_written_in_a_note_is_offered() {
    const NOTE: &str = ".sorcerer/notes/plan.md";
    let project = TempProject::with(&[(NOTE, "# Plan\n")]);
    let s = served(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::default()),
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.open(NOTE);
    s.settle(Duration::from_millis(100));
    s.type_text(
        NOTE,
        "# Plan\n\n## Plan for implementation\n\nGive me the step by step files to update here.\n",
    );
    let marks = s.marks_until(NOTE, |marks| !marks.is_empty());
    assert!(marks[0].message.starts_with("I can do this"), "{marks:?}");
    s.stop();
}

/// lackey-notes-workable: notes kept in the old place move to `.sorcerer/notes/` when the
/// server starts.
#[test]
fn notes_in_the_old_place_move_when_the_server_starts() {
    const OLD: &str = ".sorcerer/state/lackey/notes/t1-why.md";
    let project = TempProject::with(&[("src/cart.py", CART), (OLD, "# Why\n\nIt reads twice.\n")]);
    let s = served(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::default()),
            decider: None,
            researcher: None,
        },
    );
    s.open("src/cart.py");
    // The server moves the notes before it reads what the editor sent, and answers in order:
    // once it answers a request, the move is done, however slow the machine.
    s.actions("src/cart.py", 1);
    let moved = project.root.join(".sorcerer/notes/t1-why.md");
    assert_eq!(
        std::fs::read_to_string(&moved).unwrap(),
        "# Why\n\nIt reads twice.\n"
    );
    assert!(!project.root.join(OLD).exists());
    s.stop();
}

/// A served lackey whose Jev reads the cart's question as a question and finds its answer
/// `inline` this likely (`None`: Jev gives no placement, as when it cannot be asked).
fn placing_served(
    project: &TempProject,
    inline: Option<f64>,
    researcher: StubResearcher,
) -> (Served, Arc<StubJev>) {
    let jev = StubJev::saying("question", 0.95, 0.9);
    let jev = Arc::new(match inline {
        Some(inline) => jev.placing(inline),
        None => jev,
    });
    let s = served(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::default()),
            decider: Some(jev.clone()),
            researcher: Some(Arc::new(researcher)),
        },
    );
    (s, jev)
}

const ORIGIN: &str = "\u{2014} lackey \u{b7} sonnet \u{b7} $0.02 \u{b7} 2026-11-26";
const NOTE: &str = ".sorcerer/notes/2026-11-26-why-is-the-tax-not-in-here.md";

/// Asks the cart's question and saves it; gives back the marks once it is answered.
fn ask_and_save(project: &TempProject, s: &Served) -> Vec<lsp_types::Diagnostic> {
    s.open("src/cart.py");
    s.settle(Duration::from_millis(100));
    s.type_text("src/cart.py", ASKED);
    state_holds(project, s, "regions.json", "why is the tax");
    s.save("src/cart.py");
    s.marks_until("src/cart.py", answered)
}

/// Waits until the cart's buffer is `wanted`.
fn buffer_becomes(s: &Served, wanted: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while s.text("src/cart.py").as_deref() != Some(wanted) {
        assert!(
            Instant::now() < deadline,
            "the buffer never became {wanted:?}: {:?}",
            s.text("src/cart.py")
        );
        s.settle(Duration::from_millis(50));
    }
}

fn inline_answer() -> String {
    ASKED.replace(
        "here?\n",
        &format!("here?\n    # Tax is added at checkout (src/tax.py:1).\n    # {ORIGIN}\n"),
    )
}

#[test]
fn a_short_answer_is_written_under_its_question_with_an_origin_line() {
    let project = TempProject::with(&[("src/cart.py", CART), ("src/tax.py", "RATE = 2\n")]);
    let (s, jev) = placing_served(
        &project,
        Some(0.9),
        StubResearcher::replying("Tax is added at checkout (src/tax.py:1)."),
    );
    ask_and_save(&project, &s);
    buffer_becomes(&s, &inline_answer());
    // The reply's own text is shown first; the faint line replaces it once the answer is written.
    let marks = s.marks_until("src/cart.py", |marks| {
        marks
            .first()
            .is_some_and(|mark| mark.message.starts_with("answered below"))
    });
    assert!(
        marks[0].message.starts_with("answered below"),
        "{}",
        marks[0].message
    );
    let placement = &jev.placements_asked()[0];
    let said: Vec<&str> = placement
        .context
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(
        said,
        [
            "asked",
            "reply",
            "reply_shape",
            "reply_kind",
            "asked_in",
            "around"
        ]
    );
    assert!(
        s.notifications("sorcerer/note").is_empty(),
        "no note for an inline answer (R7)"
    );
    assert!(!project.root.join(NOTE).exists());
    let titles = s.titles("src/cart.py", 2);
    for title in [
        "lackey: Show code",
        "lackey: Move to a note",
        "lackey: Dismiss",
    ] {
        assert!(titles.iter().any(|t| t == title), "{title} in {titles:?}");
    }
    s.stop();
}

#[test]
fn an_answer_the_editor_refuses_because_the_person_typed_waits_on_its_mark() {
    let project = TempProject::with(&[("src/cart.py", CART), ("src/tax.py", "RATE = 2\n")]);
    let (s, _) = placing_served(
        &project,
        Some(0.9),
        StubResearcher::replying("Tax is added at checkout (src/tax.py:1)."),
    );
    s.open("src/cart.py");
    s.settle(Duration::from_millis(100));
    s.type_text("src/cart.py", ASKED);
    state_holds(&project, &s, "regions.json", "why is the tax");
    s.save("src/cart.py");
    let typed = format!("{ASKED}x = 1\n");
    s.type_unheard("src/cart.py", &typed);
    s.marks_until("src/cart.py", |marks| {
        marks
            .iter()
            .any(|mark| mark.message.starts_with("Tax is added"))
    });
    assert_eq!(
        s.text("src/cart.py").as_deref(),
        Some(typed.as_str()),
        "nothing written over what the person typed"
    );
    let titles = s.titles("src/cart.py", 2);
    for title in ["lackey: Put inline", "lackey: Move to a note"] {
        assert!(titles.iter().any(|t| t == title), "{title} in {titles:?}");
    }
    s.stop();
}

#[test]
fn an_answer_whose_question_changed_while_it_was_researched_goes_to_a_note() {
    let project = TempProject::with(&[("src/cart.py", CART), ("src/tax.py", "RATE = 2\n")]);
    let (s, _) = placing_served(
        &project,
        Some(0.9),
        StubResearcher::replying("Tax is added at checkout (src/tax.py:1).")
            .taking(Duration::from_millis(1000)),
    );
    s.open("src/cart.py");
    s.settle(Duration::from_millis(100));
    s.type_text("src/cart.py", ASKED);
    state_holds(&project, &s, "regions.json", "why is the tax");
    s.save("src/cart.py");
    s.settle(Duration::from_millis(250));
    let reworded = ASKED.replace("why is the tax not in here?", "where does the tax go?");
    s.type_text("src/cart.py", &reworded);
    let note = s.notification("sorcerer/note");
    assert!(note["uri"].as_str().unwrap().ends_with(NOTE), "{note}");
    let written = std::fs::read_to_string(project.root.join(NOTE)).unwrap();
    assert!(
        written.starts_with("# why is the tax not in here?\n\nTax is added at checkout"),
        "{written}"
    );
    s.settle(Duration::from_millis(300));
    assert_eq!(
        s.text("src/cart.py").as_deref(),
        Some(reworded.as_str()),
        "never inline under a question that is no longer there"
    );
    s.stop();
}

/// A Jev that holds every placement question until the test lets it go, so the test can act
/// while an answer is stored and not yet placed.
struct HeldJev {
    jev: StubJev,
    let_go: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl sorcerer_models::ports::decider::Decider for HeldJev {
    fn ask(
        &self,
        questions: &[sorcerer_models::domain::decide::Question],
        cancel: &sorcerer_core::Cancel,
    ) -> sorcerer_models::Result<Vec<sorcerer_models::domain::decide::Weighed>> {
        if questions
            .iter()
            .any(|question| question.kind == "placement")
        {
            let _ = self
                .let_go
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(10));
        }
        self.jev.ask(questions, cancel)
    }
}

#[test]
fn an_answer_put_inline_by_hand_while_jev_places_it_is_written_once() {
    let project = TempProject::with(&[("src/cart.py", CART), ("src/tax.py", "RATE = 2\n")]);
    let (let_go, held) = std::sync::mpsc::channel();
    let jev = HeldJev {
        jev: StubJev::saying("question", 0.95, 0.9).placing(0.9),
        let_go: std::sync::Mutex::new(held),
    };
    let s = served(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::default()),
            decider: Some(Arc::new(jev)),
            researcher: Some(Arc::new(StubResearcher::replying(
                "Tax is added at checkout (src/tax.py:1).",
            ))),
        },
    );
    s.open("src/cart.py");
    s.settle(Duration::from_millis(100));
    s.type_text("src/cart.py", ASKED);
    state_holds(&project, &s, "regions.json", "why is the tax");
    s.save("src/cart.py");
    state_holds(&project, &s, "regions.json", "Tax is added at checkout");
    s.run_action("src/cart.py", 2, "lackey: Put inline");
    s.settle(Duration::from_millis(300));
    let_go.send(()).unwrap();
    buffer_becomes(&s, &inline_answer());
    s.settle(Duration::from_millis(500));
    assert_eq!(
        s.text("src/cart.py").as_deref(),
        Some(inline_answer().as_str()),
        "written once"
    );
    s.stop();
}

#[test]
fn a_long_answer_opens_a_dated_note_beside_and_the_cursor_stays() {
    let project = TempProject::with(&[("src/cart.py", CART)]);
    let (s, _) = placing_served(
        &project,
        Some(0.2),
        StubResearcher::replying("LONG: Tax is added at checkout.\n\n- first\n- second"),
    );
    ask_and_save(&project, &s);
    let note = s.notification("sorcerer/note");
    assert!(note["uri"].as_str().unwrap().ends_with(NOTE), "{note}");
    assert_eq!(
        std::fs::read_to_string(project.root.join(NOTE)).unwrap(),
        format!(
            "# why is the tax not in here?\n\nTax is added at checkout.\n\n- first\n- second\n\n{ORIGIN}\n"
        )
    );
    assert_eq!(
        s.text("src/cart.py").as_deref(),
        Some(ASKED),
        "nothing written in"
    );
    assert!(
        s.notifications("window/showDocument").is_empty(),
        "the note opens beside; the cursor stays in the code"
    );
    let titles = s.titles("src/cart.py", 2);
    assert!(
        titles.iter().any(|t| t == "lackey: Open the answer"),
        "{titles:?}"
    );
    assert!(
        titles.iter().any(|t| t == "lackey: Put inline"),
        "{titles:?}"
    );
    s.stop();
}

#[test]
fn put_inline_and_move_to_a_note_swap_the_placement_and_record_a_label() {
    let project = TempProject::with(&[("src/cart.py", CART), ("src/tax.py", "RATE = 2\n")]);
    let (s, _) = placing_served(
        &project,
        Some(0.9),
        StubResearcher::replying("Tax is added at checkout (src/tax.py:1)."),
    );
    ask_and_save(&project, &s);
    buffer_becomes(&s, &inline_answer());
    s.run_action("src/cart.py", 2, "lackey: Move to a note");
    buffer_becomes(&s, ASKED);
    let note = s.notification("sorcerer/note");
    assert!(note["uri"].as_str().unwrap().ends_with(NOTE), "{note}");
    state_holds(&project, &s, "labels.jsonl", "\"move-to-note\"");
    s.marks_until("src/cart.py", |marks| {
        marks
            .iter()
            .any(|mark| mark.message.starts_with("answered in"))
    });
    s.run_action("src/cart.py", 2, "lackey: Put inline");
    buffer_becomes(&s, &inline_answer());
    state_holds(&project, &s, "labels.jsonl", "\"put-inline\"");
    let label = project
        .state("labels.jsonl")
        .lines()
        .next()
        .unwrap()
        .to_string();
    let label: serde_json::Value = serde_json::from_str(&label).unwrap();
    assert_eq!(label["placement"]["person"], "new-buffer");
    assert!((label["placement"]["jev_inline"].as_f64().unwrap() - 0.9).abs() < 1e-9);
    s.stop();
}

#[test]
fn with_no_jev_the_reply_waits_on_its_mark_with_both_actions() {
    let project = TempProject::with(&[("src/cart.py", CART)]);
    let (s, _) = placing_served(&project, None, StubResearcher::replying("Tax is added."));
    let marks = ask_and_save(&project, &s);
    assert!(
        marks[0].message.starts_with("Tax is added."),
        "{}",
        marks[0].message
    );
    s.settle(Duration::from_millis(300));
    assert_eq!(s.text("src/cart.py").as_deref(), Some(ASKED));
    assert!(s.notifications("sorcerer/note").is_empty());
    let titles = s.titles("src/cart.py", 2);
    assert!(
        titles.iter().any(|t| t == "lackey: Put inline"),
        "{titles:?}"
    );
    assert!(
        titles.iter().any(|t| t == "lackey: Move to a note"),
        "{titles:?}"
    );
    s.stop();
}

#[test]
fn a_second_answer_to_the_same_question_gets_a_second_note() {
    let project = TempProject::with(&[("src/cart.py", CART), ("src/shop.py", CART)]);
    let (s, _) = placing_served(
        &project,
        Some(0.1),
        StubResearcher::replying("LONG: Tax is added at checkout.\n\n- first"),
    );
    ask_and_save(&project, &s);
    s.notification("sorcerer/note");
    s.open("src/shop.py");
    s.settle(Duration::from_millis(100));
    s.type_text("src/shop.py", ASKED);
    s.marks_until("src/shop.py", |marks| !marks.is_empty());
    s.save("src/shop.py");
    let second = s.notification("sorcerer/note");
    assert!(
        second["uri"]
            .as_str()
            .unwrap()
            .ends_with("2026-11-26-why-is-the-tax-not-in-here-2.md"),
        "{second}"
    );
    assert!(project.root.join(NOTE).exists());
    s.stop();
}

#[test]
fn a_placement_is_a_ledger_row_under_the_triage_cap() {
    use sorcerer_core::adapters::jsonl_ledger::JsonlLedger;
    use sorcerer_core::ports::ledger::Ledger;
    let project = TempProject::with(&[("src/cart.py", CART)]);
    let (s, jev) = placing_served(
        &project,
        Some(0.9),
        StubResearcher::replying("Tax is added."),
    );
    s.open("src/cart.py");
    s.settle(Duration::from_millis(100));
    s.type_text("src/cart.py", ASKED);
    state_holds(&project, &s, "regions.json", "why is the tax");
    let ledger =
        JsonlLedger::for_project(&support::open_with_vendored_grammars(&s.root).unwrap()).unwrap();
    ledger
        .append(&sorcerer_core::domain::errand::Errand {
            at: "2026-11-26T15:00:00Z".parse().unwrap(),
            product: "lackey".into(),
            verb: "place".into(),
            model: "jev".into(),
            provider: "jev".into(),
            cost_usd: Some(0.20),
            input_tokens: 0,
            output_tokens: 0,
            seconds: 1.0,
            ok: true,
            note: None,
        })
        .unwrap();
    s.save("src/cart.py");
    let marks = s.marks_until("src/cart.py", answered);
    assert!(
        marks[0].message.starts_with("Tax is added."),
        "the cap is spent: it waits on its mark: {}",
        marks[0].message
    );
    assert!(jev.placements_asked().is_empty());
    assert!(
        s.jev_verbs
            .lock()
            .unwrap()
            .iter()
            .any(|verb| verb == "place"),
        "{:?}",
        s.jev_verbs
    );
    s.stop();
}

/// Whether the marks hold an answer: some mark, none of them the at-save hint.
fn answered(marks: &[lsp_types::Diagnostic]) -> bool {
    !marks.is_empty()
        && marks
            .iter()
            .all(|mark| !mark.message.contains("when you save"))
}

/// What `lackey.taskState` answers now.
fn task_state(s: &Served) -> serde_json::Value {
    let id = s.request(
        "workspace/executeCommand",
        json!({ "command": "lackey.taskState", "arguments": [] }),
    );
    s.response(id).response_result.unwrap()
}

/// Waits until `lackey.taskState` says a task runs. *Do this* answers before its task starts
/// (it starts on a thread), so a test that looks at the task right after it can be too early
/// on a slow machine.
fn task_runs(s: &Served) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while task_state(s)["state"] != "running" {
        assert!(Instant::now() < deadline, "{}", task_state(s));
        s.settle(Duration::from_millis(50));
    }
}

/// Waits until a file on disk holds what `wanted` accepts; its text then.
fn file_becomes(s: &Served, path: &Path, wanted: impl Fn(&str) -> bool) -> String {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        if wanted(&text) {
            return text;
        }
        assert!(Instant::now() < deadline, "{}: {text}", path.display());
        s.settle(Duration::from_millis(50));
    }
}

/// A served lackey whose editor handles `sorcerer/task`, running an instruction on `FILE`'s
/// claim with the agent playing `script`.
fn task_handled(project: &TempProject, script: Vec<Step>) -> Served {
    let s = served_handling(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::playing(script)),
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
        &["sorcerer/task"],
    );
    s.open(FILE);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| !marks.is_empty());
    s
}

fn plan_of(states: &[(&str, StepState)]) -> Step {
    let steps = states
        .iter()
        .map(|(text, state)| PlanStep {
            text: text.to_string(),
            state: *state,
        })
        .collect();
    Step::Event(AgentEvent::Plan { steps })
}

fn said(text: &str) -> Step {
    Step::Event(AgentEvent::Text {
        text: text.into(),
        parent: None,
    })
}

/// 2026-12-03 (R5): an editor that handles `sorcerer/task` is sent the task's whole state, to
/// draw its corner line and task buffer from: the steps, the files with their saved state, the
/// journal's tail; once more when it ends.
#[test]
fn a_client_that_handles_task_gets_steps_files_and_journal() {
    let project = TempProject::with(&[(FILE, BEFORE)]);
    let s = task_handled(
        &project,
        vec![
            plan_of(&[
                ("add the check", StepState::Doing),
                ("run the tests", StepState::Waiting),
            ]),
            said("Reading the booking first."),
            // the first write is refused with the buffer's unsaved text, the second lands
            edit_to_after(),
            plan_of(&[
                ("add the check", StepState::Done),
                ("run the tests", StepState::Doing),
            ]),
            Step::Hang,
        ],
    );
    s.run_action(FILE, 5, "lackey: do this");
    let sent = s.notifications_until("sorcerer/task", |view| {
        view["steps"][0]["state"] == "done"
            && view["files"].as_array().is_some_and(|f| !f.is_empty())
    });
    let (_, view) = sent.last().unwrap();
    assert!(view["task"].as_str().unwrap().starts_with('t'), "{view}");
    assert_eq!(
        view["title"],
        "cancelling less than two hours before the slot\u{2026}"
    );
    assert_eq!(view["state"], "running");
    assert_eq!(view["standing"], "working");
    assert_eq!(view["startedAt"], "2026-11-26T20:00:00Z");
    assert_eq!(view["earlierSeconds"], 0);
    assert_eq!(view["capUsd"], 2.0);
    assert_eq!(view["home"], json!({ "uri": s.uri(FILE), "line": 4 }));
    assert!(
        view["text"].as_str().unwrap().starts_with("1 of 2 \u{b7} "),
        "{view}"
    );
    assert_eq!(
        view["steps"],
        json!([{ "text": "add the check", "state": "done" }, { "text": "run the tests", "state": "doing" }])
    );
    let file = &view["files"][0];
    assert_eq!(file["uri"], s.uri(FILE));
    assert_eq!(file["relative"], FILE);
    // the claim was in the buffer before: the task added the two lines of the check under it
    assert_eq!(file["line"], 6);
    assert_eq!(
        (file["added"].as_u64(), file["taken"].as_u64()),
        (Some(2), Some(0)),
        "{file}"
    );
    assert_eq!(
        (file["saved"].as_str(), file["new"].as_bool()),
        (Some("unsaved"), Some(false))
    );
    let journal: Vec<(String, String)> = view["journal"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["kind"].as_str().unwrap().into(),
                entry["text"].as_str().unwrap().into(),
            )
        })
        .collect();
    for wanted in [
        ("said", "Reading the booking first."),
        ("step done", "add the check"),
    ] {
        assert!(
            journal.contains(&(wanted.0.to_string(), wanted.1.to_string())),
            "{wanted:?} in {journal:?}"
        );
    }
    s.run_action(FILE, 5, "lackey: Stop this task");
    let sent = s.notifications_until("sorcerer/task", |view| view["standing"] == "ended");
    let (_, ended) = sent.last().unwrap();
    assert_eq!(ended["state"], "stopped");
    assert!(
        ended["text"]
            .as_str()
            .unwrap()
            .starts_with("lackey: stopped"),
        "{ended}"
    );
    assert_eq!(ended["files"][0]["relative"], FILE);
    s.stop();
}

/// An editor that does not list `sorcerer/task` is never sent it: it has the progress line and
/// the marks, as before.
#[test]
fn a_client_that_does_not_handle_task_gets_no_task_message() {
    let project = TempProject::with(&[(FILE, BEFORE)]);
    let s = served(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::playing(vec![
                said("Reading the booking first."),
                Step::Hang,
            ])),
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.open(FILE);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| !marks.is_empty());
    s.run_action(FILE, 5, "lackey: do this");
    // it can still ask
    task_runs(&s);
    s.settle(Duration::from_millis(500));
    assert!(s.notifications("sorcerer/task").is_empty());
    s.run_action(FILE, 5, "lackey: Stop this task");
    s.shown_message("lackey: stopped");
    assert!(s.notifications("sorcerer/task").is_empty());
    s.stop();
}

/// A task buffer opened cold asks for the task: the running one, else the last one still
/// marked, else `null`.
#[test]
fn the_task_state_command_answers_with_the_current_task_or_null() {
    let project = TempProject::with(&[(FILE, BEFORE)]);
    let s = task_handled(&project, vec![edit_to_after(), Step::Hang]);
    assert_eq!(task_state(&s), json!(null), "before any task");
    s.run_action(FILE, 5, "lackey: do this");
    s.notifications_until("sorcerer/task", |view| {
        view["files"].as_array().is_some_and(|f| !f.is_empty())
    });
    let running = task_state(&s);
    assert_eq!(running["state"], "running");
    assert_eq!(running["files"][0]["relative"], FILE);
    s.run_action(FILE, 5, "lackey: Stop this task");
    s.shown_message("lackey: stopped");
    let stopped = task_state(&s);
    assert_eq!(
        (stopped["state"].as_str(), stopped["standing"].as_str()),
        (Some("stopped"), Some("ended"))
    );
    assert_eq!(stopped["task"], running["task"]);
    // saving its one file keeps it: nothing is marked, so there is no task to show
    s.save(FILE);
    s.settle(Duration::from_millis(300));
    assert_eq!(task_state(&s), json!(null));
    s.stop();
}

/// The view is sent at most once a quarter second (here, once an hour, so no wall clock
/// decides what is seen): the first change is sent at once, the 60 sentences after it wait for
/// their turn and ride together, and the end is sent at once, dropping the send that waits; the
/// ended view carries every entry of the journal, not a tail: 60 sentences and the final text.
#[test]
fn task_messages_are_sent_at_most_four_times_a_second() {
    let project = TempProject::with(&[(FILE, BEFORE)]);
    let mut script = Vec::new();
    for n in 0..60 {
        script.push(said(&format!("sentence {n}")));
    }
    script.push(Step::Finish(0.1));
    let s = served_paced(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::playing(script)),
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
        &["sorcerer/task"],
        Duration::from_secs(3600),
    );
    s.open(FILE);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| !marks.is_empty());
    s.run_action(FILE, 5, "lackey: do this");
    let sent = s.notifications_until("sorcerer/task", |view| view["standing"] == "ended");
    let standings: Vec<&serde_json::Value> =
        sent.iter().map(|(_, view)| &view["standing"]).collect();
    assert_eq!(standings, [&json!("working"), &json!("ended")], "{sent:?}");
    let (_, ended) = sent.last().unwrap();
    let journal = ended["journal"].as_array().unwrap();
    assert_eq!(journal.len(), 61);
    assert_eq!(journal[0]["text"], "sentence 0");
    // the agent's last sentence, then the final text it ended its turn with
    assert_eq!(journal[59]["text"], "sentence 59");
    assert_eq!(journal[60]["kind"], "notify (final text)");
    s.stop();
}

/// 2026-12-03: lackey never saves, and the person saves a task's files themselves: the task's
/// view says at once which are saved, so a task buffer's `●` goes when the file is written.
#[test]
fn saving_a_tasks_file_sends_the_task_state_with_it_saved() {
    let project = TempProject::with(&[(FILE, BEFORE)]);
    let s = task_handled(&project, vec![edit_to_after(), Step::Hang]);
    s.run_action(FILE, 5, "lackey: do this");
    s.notifications_until("sorcerer/task", |view| {
        view["files"][0]["saved"] == "unsaved"
    });
    s.save(FILE);
    let sent = s.notifications_until("sorcerer/task", |view| view["files"][0]["saved"] == "saved");
    let (_, saved) = sent.last().unwrap();
    assert_eq!(saved["state"], "running");
    assert_eq!(task_state(&s)["files"][0]["saved"], "saved");
    s.run_action(FILE, 5, "lackey: Stop this task");
    let done = s.shown_message("lackey: stopped");
    assert!(
        done.contains(" \u{b7} 1 file \u{b7} "),
        "saved, so not counted: {done}"
    );
    s.stop();
}

/// 2026-12-04: a task's file closed without saving (`:bd!`) has lost the task's write: the
/// task's view says `closedUnsaved`, so the task buffer's `s` can tell there is nothing to save,
/// and the done message does not count it as not saved.
#[test]
fn closing_a_tasks_file_unsaved_says_its_write_is_lost() {
    let project = TempProject::with(&[(FILE, BEFORE)]);
    let s = task_handled(
        &project,
        vec![
            // the instruction is unsaved: the first write is refused, the second lands
            edit_to_after(),
            Step::Hang,
        ],
    );
    s.run_action(FILE, 5, "lackey: do this");
    s.notifications_until("sorcerer/task", |view| {
        view["files"][0]["saved"] == "unsaved"
    });
    s.close(FILE);
    s.notifications_until("sorcerer/task", |view| {
        view["files"][0]["saved"] == "closedUnsaved"
    });
    assert_eq!(task_state(&s)["files"][0]["saved"], "closedUnsaved");
    s.open(FILE);
    s.run_action(FILE, 5, "lackey: Stop this task");
    let done = s.shown_message("lackey: stopped");
    assert!(
        done.contains(" \u{b7} 1 file \u{b7} "),
        "lost, so not counted as not saved: {done}"
    );
    s.stop();
}

/// 2026-12-04: a finished task that is not the last one the server heard keeps its done message
/// and its journal, so the task buffer can draw it whole when its save sends its view again.
#[test]
fn an_older_finished_tasks_view_keeps_its_done_message_and_journal() {
    let project = TempProject::with(&[(FILE, BEFORE)]);
    let agent = ScriptedAgent::playing(vec![
        said("The first task's sentence."),
        edit_to_after(),
        Step::Finish(0.1),
    ])
    .then(vec![said("The second task's sentence."), Step::Finish(0.1)]);
    let s = served_handling(
        &project.root,
        Doubles {
            agent: Arc::new(agent),
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
        &["sorcerer/task"],
    );
    s.open(FILE);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| !marks.is_empty());
    s.run_action(FILE, 5, "lackey: do this");
    s.shown_message("lackey: done");
    let first = task_state(&s)["task"].as_str().unwrap().to_string();
    // another instruction, so another task: the one the server heard last
    s.type_text(FILE, &AFTER.replace("less than", "more than"));
    let patience = Instant::now() + Duration::from_secs(10);
    while s.actions(FILE, 5).is_empty() && Instant::now() < patience {
        s.settle(Duration::from_millis(100));
    }
    s.run_action(FILE, 5, "lackey: do this");
    s.shown_message("lackey: done");
    s.save(FILE);
    let sent = s.notifications_until("sorcerer/task", |view| {
        view["task"] == first.as_str() && view["state"] == "kept"
    });
    let (_, view) = sent.last().unwrap();
    assert!(
        view["text"].as_str().unwrap().starts_with("lackey: done"),
        "the done message, not an empty sentence: {view}"
    );
    let said: Vec<&str> = view["journal"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|entry| entry["text"].as_str())
        .collect();
    assert!(said.contains(&"The first task's sentence."), "{said:?}");
    s.stop();
}

const TEST_FILE: &str = "src/cancel_booking__test.py";
const TEST_BEFORE: &str = "def test_nothing():\n    pass\n";
const TEST_AFTER: &str =
    "def test_nothing():\n    pass\n\n\ndef test_too_late():\n    assert True\n";

/// A task that changed `FILE` and `TEST_FILE` and is done, nothing saved, on an editor that
/// lists `handles`.
fn two_files_changed(handles: &[&str]) -> (TempProject, Served) {
    let project = TempProject::with(&[(FILE, BEFORE), (TEST_FILE, TEST_BEFORE)]);
    let agent = Arc::new(ScriptedAgent::playing(vec![
        read_whole(TEST_FILE),
        Step::Tool(
            "write_file",
            json!({ "path": TEST_FILE, "text": TEST_AFTER }),
        ),
        edit_to_after(),
        Step::Finish(0.1),
    ]));
    let s = served_handling(
        &project.root,
        Doubles {
            agent,
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
        handles,
    );
    s.open(FILE);
    s.open(TEST_FILE);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| !marks.is_empty());
    s.run_action(FILE, 5, "lackey: do this");
    s.shown_message("lackey: done");
    s.marks_until(FILE, |marks| {
        marks.iter().any(|m| m.message.starts_with("\u{2726}"))
    });
    (project, s)
}

/// The uris of the files a `sorcerer/save` names, sorted.
fn saved_uris(save: &serde_json::Value) -> Vec<String> {
    let mut uris: Vec<String> = save["uris"]
        .as_array()
        .unwrap()
        .iter()
        .map(|uri| uri.as_str().unwrap().to_string())
        .collect();
    uris.sort();
    uris
}

/// 2026-12-04 (R9, design section 6 point 4): *Keep this task (save its N files)* on the
/// task's mark asks the editor, with `sorcerer/save`, to save the files the task wrote; the
/// editor's saves then keep the task like any save.
#[test]
fn keep_this_task_sends_save_with_its_unsaved_files() {
    let (project, s) = two_files_changed(&["sorcerer/save"]);
    let mut wanted = vec![s.uri(FILE), s.uri(TEST_FILE)];
    wanted.sort();
    assert!(
        s.titles(FILE, 7)
            .contains(&"lackey: Keep this task (save its 2 files)".to_string()),
        "{:?}",
        s.titles(FILE, 7)
    );
    s.run_action(FILE, 7, "lackey: Keep this task");
    let save = s.notification("sorcerer/save");
    assert_eq!(saved_uris(&save), wanted, "both files, nothing else");
    assert_eq!(
        project.read(FILE),
        BEFORE,
        "lackey asked; it saved nothing itself"
    );
    // the editor does what it was asked
    s.save(FILE);
    s.save(TEST_FILE);
    state_holds(&project, &s, "tasks.jsonl", r#""state":"kept""#);
    s.stop();
}

#[test]
fn a_client_without_save_gets_the_list_as_a_message() {
    let (_project, s) = two_files_changed(&["sorcerer/ghost"]);
    s.run_action(FILE, 7, "lackey: Keep this task");
    let said = s.shown_message("lackey: save these");
    assert!(
        said.contains(FILE) && said.contains(TEST_FILE),
        "the list: {said}"
    );
    assert!(s.notifications("sorcerer/save").is_empty());
    s.stop();
}

/// R9: lackey never saves by itself: not at the task's end, not on a save of one file, not
/// when the action is not run.
#[test]
fn lackey_never_saves_unasked() {
    let (project, s) = two_files_changed(&["sorcerer/save"]);
    s.save(FILE);
    s.settle(Duration::from_millis(300));
    assert!(s.notifications("sorcerer/save").is_empty());
    assert_eq!(
        project.read(TEST_FILE),
        TEST_BEFORE,
        "the other is not saved"
    );
    s.stop();
}

/// 2026-12-04: keeping a task that waits on its question asks for its files to be saved and
/// ends nothing: the task is still `waiting`, with its question, so its answer still resumes
/// it. (That the saves that follow end nothing either is `fix-kept-waiting`'s.)
#[test]
fn keeping_a_waiting_task_saves_its_files_without_ending_its_wait() {
    use lackey::adapters::jsonl_task_store::JsonlTaskStore;
    use lackey::domain::task::{OpenQuestion, TaskRecord, TaskState};
    use lackey::ports::task_store::TaskStore;

    let (project, s) = two_files_changed(&["sorcerer/save"]);
    // the turn ended with a question nobody answered yet: the task waits on it
    let store = JsonlTaskStore::at(project.root.join(".sorcerer/state/lackey/tasks.jsonl"));
    let ended = store.read().unwrap().tasks.pop().unwrap();
    let waiting = TaskRecord {
        state: TaskState::Waiting,
        question: Some(OpenQuestion {
            id: "q1".into(),
            text: "Refuse at two hours, or at one?".into(),
            options: Vec::new(),
            default: None,
            placed: Default::default(),
        }),
        ..ended
    };
    store.append(&waiting).unwrap();

    s.run_action(FILE, 7, "lackey: Keep this task");
    let save = s.notification("sorcerer/save");
    assert_eq!(saved_uris(&save).len(), 2, "its files are asked for");
    s.settle(Duration::from_millis(300));
    let after = store.read().unwrap().tasks.pop().unwrap();
    assert_eq!(after.state, TaskState::Waiting);
    assert_eq!(after.question, waiting.question);
    s.stop();
}

/// 2026-12-04: the whole of *Keep* on a task that waits on its question: the action asks for
/// the files, the editor saves them, and the task is still `waiting` with its question, its
/// view says so, and a second save records nothing more.
#[test]
fn keeping_a_waiting_task_then_the_editors_saves_leave_it_waiting() {
    use lackey::adapters::jsonl_task_store::JsonlTaskStore;
    use lackey::domain::task::{OpenQuestion, TaskRecord, TaskState};
    use lackey::ports::task_store::TaskStore;

    let (project, s) = two_files_changed(&["sorcerer/save"]);
    let store = JsonlTaskStore::at(project.root.join(".sorcerer/state/lackey/tasks.jsonl"));
    let ended = store.read().unwrap().tasks.pop().unwrap();
    let waiting = TaskRecord {
        state: TaskState::Waiting,
        question: Some(OpenQuestion {
            id: "q1".into(),
            text: "Refuse at two hours, or at one?".into(),
            options: Vec::new(),
            default: None,
            placed: Default::default(),
        }),
        ..ended
    };
    store.append(&waiting).unwrap();

    s.run_action(FILE, 7, "lackey: Keep this task");
    assert_eq!(saved_uris(&s.notification("sorcerer/save")).len(), 2);
    // what the editor does with the request
    s.save(FILE);
    s.save(TEST_FILE);
    s.settle(Duration::from_millis(500));

    let after = store.read().unwrap().tasks.pop().unwrap();
    assert_eq!(after.state, TaskState::Waiting);
    assert_eq!(after.question, waiting.question);
    let view = task_state(&s);
    assert_eq!(
        (view["state"].as_str(), view["standing"].as_str()),
        (Some("waiting"), Some("waitingForAnswer"))
    );
    s.stop();
}

/// 2026-12-04: a file the person closed unsaved has lost the task's write: the action says
/// so, saves what can be saved, and never lists the closed file as saved.
#[test]
fn a_file_closed_unsaved_is_not_listed_and_the_action_says_so() {
    let (_project, s) = two_files_changed(&["sorcerer/save"]);
    s.close(TEST_FILE);
    let title = "lackey: Keep this task (save its 1 file; 1 closed unsaved)";
    let mut seen = Vec::new();
    for _ in 0..50 {
        seen = s.titles(FILE, 7);
        if seen.iter().any(|t| t == title) {
            break;
        }
        s.settle(Duration::from_millis(100));
    }
    assert!(seen.iter().any(|t| t == title), "{seen:?}");
    s.run_action(FILE, 7, "lackey: Keep this task");
    assert_eq!(saved_uris(&s.notification("sorcerer/save")), [s.uri(FILE)]);
    let said = s.shown_message("lackey: closed without saving");
    assert!(said.contains(TEST_FILE), "{said}");
    s.stop();
}

/// 2026-12-04: when every file the task wrote was closed unsaved, nothing can be saved and the
/// action says that, sending no `sorcerer/save`.
#[test]
fn a_task_whose_files_are_all_closed_unsaved_has_nothing_to_save() {
    let (_project, s) = two_files_changed(&["sorcerer/save"]);
    s.close(FILE);
    s.close(TEST_FILE);
    s.open(FILE);
    let title = "lackey: Keep this task (its 2 files were closed unsaved)";
    let mut seen = Vec::new();
    for _ in 0..50 {
        seen = s.titles(FILE, 7);
        if seen.iter().any(|t| t == title) {
            break;
        }
        s.settle(Duration::from_millis(100));
    }
    assert!(seen.iter().any(|t| t == title), "{seen:?}");
    s.run_action(FILE, 7, "lackey: Keep this task");
    s.shown_message("lackey: closed without saving");
    assert!(s.notifications("sorcerer/save").is_empty());
    s.stop();
}

/// A task parked with its question costs nothing and waits for the answer, however long: a
/// server that starts again leaves it waiting, while a task it finds running is interrupted.
#[test]
fn a_waiting_task_is_still_waiting_after_the_server_restarts() {
    use lackey::adapters::jsonl_task_store::JsonlTaskStore;
    use lackey::domain::task::{OpenQuestion, TaskRecord, TaskState};
    use lackey::ports::task_store::TaskStore;

    let project = TempProject::with(&[(FILE, BEFORE)]);
    let store = JsonlTaskStore::at(project.root.join(".sorcerer/state/lackey/tasks.jsonl"));
    let started = "2026-11-26T19:00:00Z".parse().unwrap();
    let running = TaskRecord::started("t-running", "do one", FILE, 1, started);
    let waiting = TaskRecord {
        state: TaskState::Waiting,
        session_id: Some("s-kept".into()),
        question: Some(OpenQuestion {
            id: "q1".into(),
            text: "Rename the orders table too?".into(),
            options: Vec::new(),
            default: None,
            placed: Default::default(),
        }),
        ..TaskRecord::started("t-waiting", "do two", FILE, 2, started)
    };
    store.append(&running).unwrap();
    store.append(&waiting).unwrap();
    let s = served(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::default()),
            decider: None,
            researcher: None,
        },
    );
    state_holds(&project, &s, "tasks.jsonl", r#""state":"interrupted""#);
    let tasks = store.read().unwrap().tasks;
    let state_of = |id: &str| tasks.iter().find(|task| task.id == id).unwrap().state;
    assert_eq!(state_of("t-running"), TaskState::Interrupted);
    assert_eq!(state_of("t-waiting"), TaskState::Waiting);
    assert_eq!(tasks[1].question, waiting.question);
    // its question is up again, with its actions, so an answer resumes it
    s.open(FILE);
    s.marks_until(FILE, |marks| {
        marks.iter().any(|mark| {
            mark.message
                .starts_with("lackey asks: Rename the orders table too?")
        })
    });
    assert!(
        s.titles(FILE, 2)
            .contains(&"lackey: Go to lackey's question".to_string())
    );
    s.stop();
}

// Questions as text (design 2.2–2.4): a question of the agent's placed by Jev under the
// instruction or in the task's note, answered in the person's words under it, sent only by
// *send this answer*, parked after the wait and resumed by a later answer.

const ASKED_IN: &str = "src/cancel.py";
const QUESTION_LINE: &str = "    # lackey asks: Rename the table too?\n";

fn rename_ask() -> Step {
    Step::Tool(
        "ask",
        json!({ "question": "Rename the table too?", "options": ["rename it", "keep it"], "default": "keep it" }),
    )
}

/// A task asked in a comment of `src/cancel.py` (`COMMENTED`, the instruction on line 2) whose
/// agent plays `script`, then `later` for each resumed run; its live wait is `wait_seconds`.
struct Asking {
    project: TempProject,
    s: Served,
    agent: Arc<ScriptedAgent>,
}

fn asking(jev: StubJev, script: Vec<Step>, later: Vec<Vec<Step>>, wait_seconds: u64) -> Asking {
    asking_handling(jev, script, later, wait_seconds, &["sorcerer/note"])
}

fn asking_handling(
    jev: StubJev,
    script: Vec<Step>,
    later: Vec<Vec<Step>>,
    wait_seconds: u64,
    handles: &[&str],
) -> Asking {
    let config = format!("[lackey]\nask_timeout_seconds = {wait_seconds}\n");
    let project = TempProject::with(&[
        (
            ASKED_IN,
            "def handle(booking_id):\n    delete(booking_id)\n",
        ),
        ("README.md", "# Bookings\n"),
        (".sorcerer/config.toml", config.as_str()),
    ]);
    let agent = Arc::new(
        later
            .into_iter()
            .fold(ScriptedAgent::playing(script), ScriptedAgent::then),
    );
    let s = served_handling(
        &project.root,
        Doubles {
            agent: agent.clone(),
            decider: Some(Arc::new(jev)),
            researcher: None,
        },
        handles,
    );
    s.open(ASKED_IN);
    s.settle(Duration::from_millis(100));
    s.type_text(ASKED_IN, COMMENTED);
    s.marks_until(ASKED_IN, |marks| !marks.is_empty());
    s.run_action(ASKED_IN, 2, "lackey: do this");
    Asking { project, s, agent }
}

/// Waits until a buffer's text is what `wanted` accepts.
fn text_becomes(s: &Served, file: &str, wanted: impl Fn(&str) -> bool) -> String {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(text) = s.text(file).filter(|text| wanted(text)) {
            return text;
        }
        assert!(Instant::now() < deadline, "{file}: {:?}", s.text(file));
        s.settle(Duration::from_millis(50));
    }
}

fn with_question() -> String {
    COMMENTED.replace("two hours\n", &format!("two hours\n{QUESTION_LINE}"))
}

fn with_answer(answer: &str) -> String {
    COMMENTED.replace(
        "two hours\n",
        &format!("two hours\n{QUESTION_LINE}    # {answer}\n"),
    )
}

/// Waits until the question is put to the person: the `lackey asks (…)` message, said once
/// the server keeps the question. Its text lands a moment before (under the instruction, or in
/// the task's note), and until the server keeps it no line offers *send this answer*: a test
/// that waits only for the text can ask for the actions too early on a slow machine.
fn question_asked(s: &Served) {
    s.shown_message("lackey asks (");
}

/// Waits until the question is up: its wait mark is drawn.
fn question_up(s: &Served) {
    s.marks_until(ASKED_IN, |marks| {
        marks
            .iter()
            .any(|mark| mark.message.starts_with("lackey waits"))
    });
}

fn agent_replies(agent: &ScriptedAgent) -> Vec<String> {
    agent
        .replies()
        .into_iter()
        .map(|reply| reply.text)
        .collect()
}

#[test]
fn a_quick_question_is_written_under_the_instruction_and_the_line_below_is_the_answer() {
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
        vec![rename_ask(), Step::Finish(0.2)],
        Vec::new(),
        60,
    );
    let s = &a.s;
    text_becomes(s, ASKED_IN, |text| text == with_question());
    let asks = s.shown_message("lackey asks (refuse cancellations under two hours)");
    assert!(asks.contains(": Rename the table too? · "), "{asks}");
    let marks = s.marks_until(ASKED_IN, |marks| {
        marks
            .iter()
            .any(|mark| mark.message == "lackey waits for your answer: type it below, or pick one")
    });
    let waits = marks
        .iter()
        .find(|mark| mark.message.starts_with("lackey waits"))
        .unwrap();
    assert_eq!(waits.range.start.line, 2, "on the question's line");
    s.type_text(ASKED_IN, &with_answer("keep it, but add a TODO"));
    s.marks_until(ASKED_IN, |marks| {
        marks.iter().any(|mark| {
            mark.message == "your answer · lackey: send this answer sends it"
                && mark.range.start.line == 3
        })
    });
    s.run_action(ASKED_IN, 4, "lackey: send this answer");
    s.shown_message("lackey: done");
    assert_eq!(
        agent_replies(&a.agent)[0],
        "the person answered: keep it, but add a TODO"
    );
    a.s.stop();
}

#[test]
fn a_finished_tasks_question_and_answer_leave_the_code_file() {
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
        vec![rename_ask(), Step::Finish(0.2)],
        Vec::new(),
        60,
    );
    let s = &a.s;
    text_becomes(s, ASKED_IN, |text| text == with_question());
    question_asked(s);
    s.type_text(ASKED_IN, &with_answer("keep it"));
    s.settle(Duration::from_millis(100));
    s.run_action(ASKED_IN, 4, "lackey: send this answer");
    s.shown_message("lackey: done");
    text_becomes(s, ASKED_IN, |text| text == COMMENTED);
    let task: serde_json::Value =
        serde_json::from_str(a.project.state("tasks.jsonl").lines().next().unwrap()).unwrap();
    let journal = a.project.state(&format!(
        "tasks/{}/journal.md",
        task["id"].as_str().unwrap()
    ));
    assert!(
        journal.contains("Rename the table too?\n→ keep it"),
        "{journal}"
    );
    a.s.stop();
}

#[test]
fn an_option_picked_on_the_question_answers_it() {
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
        vec![rename_ask(), Step::Finish(0.2)],
        Vec::new(),
        60,
    );
    let s = &a.s;
    text_becomes(s, ASKED_IN, |text| text == with_question());
    s.marks_until(ASKED_IN, |marks| {
        marks
            .iter()
            .any(|mark| mark.message.starts_with("lackey waits"))
    });
    let titles = s.titles(ASKED_IN, 3);
    for title in [
        "lackey: answer \"rename it\"",
        "lackey: answer \"keep it\"",
        "lackey: answer with its default (keep it)",
        "lackey: Move to a note",
        "lackey: Dismiss",
    ] {
        assert!(titles.contains(&title.to_string()), "{title} in {titles:?}");
    }
    s.run_action(ASKED_IN, 3, "lackey: answer \"rename it\"");
    s.shown_message("lackey: done");
    assert_eq!(agent_replies(&a.agent)[0], "the person answered: rename it");
    a.s.stop();
}

#[test]
fn saving_does_not_send_an_answer() {
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
        vec![rename_ask(), Step::Finish(0.2)],
        Vec::new(),
        2,
    );
    let s = &a.s;
    text_becomes(s, ASKED_IN, |text| text == with_question());
    s.type_text(ASKED_IN, &with_answer("keep it"));
    s.save(ASKED_IN);
    let paused = s.shown_message("lackey: paused with a question");
    assert!(
        paused.ends_with("lackey: Go to lackey's question to answer"),
        "{paused}"
    );
    assert_eq!(
        agent_replies(&a.agent)[0],
        "No answer yet. Finish what does not depend on it, then stop; you will be resumed with the answer."
    );
    state_holds(&a.project, s, "tasks.jsonl", r#""state":"waiting""#);
    a.s.stop();
}

#[test]
fn an_answer_to_a_waiting_task_resumes_its_session_from_the_editor() {
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
        vec![rename_ask(), Step::Finish(0.2)],
        vec![vec![Step::Finish(0.3)]],
        1,
    );
    let s = &a.s;
    s.shown_message("lackey: paused with a question");
    s.type_text(ASKED_IN, &with_answer("keep it"));
    s.settle(Duration::from_millis(100));
    s.run_action(ASKED_IN, 4, "lackey: send this answer");
    s.shown_message("lackey: answer sent · resuming…");
    s.shown_message("lackey: done");
    let requests = a.agent.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 2);
    assert!(
        matches!(
            &requests[1].session,
            lackey::ports::agent::Session::Resumed(_)
        ),
        "{:?}",
        requests[1].session
    );
    assert!(
        requests[1].prompt.contains("keep it"),
        "{}",
        requests[1].prompt
    );
    assert!(requests[1].prompt.contains("Rename the table too?"));
    // the answer reaches the agent as the answer, not also as an edit of the person's to keep
    assert!(
        !requests[1].prompt.contains("# keep it") && !requests[1].prompt.contains("lackey asks:"),
        "{}",
        requests[1].prompt
    );
    text_becomes(s, ASKED_IN, |text| text == COMMENTED);
    a.s.stop();
}

/// A step that holds the agent until the gate is opened, and the gate.
fn gate() -> (Step, Arc<AtomicBool>) {
    let open = Arc::new(AtomicBool::new(false));
    let held = open.clone();
    let wait = move || {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !held.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    (Step::Do(Arc::new(wait)), open)
}

/// Waits until the agent has had `count` replies to its calls.
fn agent_has_replies(a: &Asking, count: usize) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while agent_replies(&a.agent).len() < count {
        assert!(Instant::now() < deadline, "{:?}", agent_replies(&a.agent));
        a.s.settle(Duration::from_millis(50));
    }
}

#[test]
fn an_answer_sent_while_the_run_goes_on_is_held_and_resumes_the_task_when_it_parks() {
    let (holds, open) = gate();
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
        vec![rename_ask(), holds, Step::Finish(0.2)],
        vec![vec![Step::Finish(0.3)]],
        1,
    );
    let s = &a.s;
    // the wait is over and the agent finishes what does not depend on the answer
    agent_has_replies(&a, 1);
    assert!(agent_replies(&a.agent)[0].starts_with("No answer yet."));
    s.type_text(ASKED_IN, &with_answer("keep it"));
    s.settle(Duration::from_millis(100));
    s.run_action(ASKED_IN, 4, "lackey: send this answer");
    s.shown_message("lackey: answer kept · it is sent when the task pauses");
    // closed at once: a second press has nothing to send
    assert!(
        !s.titles(ASKED_IN, 4)
            .contains(&"lackey: send this answer".to_string())
    );
    assert_eq!(a.agent.requests.lock().unwrap().len(), 1);
    open.store(true, Ordering::SeqCst);
    s.shown_message("lackey: paused with a question");
    s.shown_message("lackey: answer sent · resuming…");
    s.shown_message("lackey: done");
    let requests = a.agent.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 2, "the answer was sent once");
    assert!(
        requests[1].prompt.contains("keep it") && requests[1].prompt.contains("Rename the table"),
        "{}",
        requests[1].prompt
    );
    text_becomes(s, ASKED_IN, |text| text == COMMENTED);
    a.s.stop();
}

#[test]
fn a_question_dismissed_while_the_run_goes_on_ends_the_task_done_when_it_parks() {
    let (holds, open) = gate();
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
        vec![rename_ask(), holds, Step::Finish(0.2)],
        Vec::new(),
        1,
    );
    let s = &a.s;
    agent_has_replies(&a, 1);
    s.run_action(ASKED_IN, 3, "lackey: Dismiss");
    s.shown_message("lackey: question dismissed · the task ends when it pauses");
    open.store(true, Ordering::SeqCst);
    s.shown_message("lackey: paused with a question");
    s.shown_message("lackey: question dismissed · refuse cancellations");
    state_holds(&a.project, s, "tasks.jsonl", r#""state":"done""#);
    text_becomes(s, ASKED_IN, |text| text == COMMENTED);
    a.s.stop();
}

#[test]
fn an_answer_the_agent_never_took_can_be_sent_again() {
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
        vec![rename_ask(), Step::Finish(0.2)],
        // the first resumed run ends before anything comes from it; the second takes the answer
        vec![Vec::new(), vec![Step::Finish(0.3)]],
        1,
    );
    let s = &a.s;
    s.shown_message("lackey: paused with a question");
    s.type_text(ASKED_IN, &with_answer("keep it"));
    s.settle(Duration::from_millis(100));
    s.run_action(ASKED_IN, 4, "lackey: send this answer");
    s.shown_message("lackey: answer sent · resuming…");
    s.shown_message("lackey: claude ended before it took your answer");
    // the question and the answer are still there, and the question is open again
    assert_eq!(s.text(ASKED_IN).unwrap(), with_answer("keep it"));
    question_up(s);
    s.run_action(ASKED_IN, 4, "lackey: send this answer");
    s.shown_message("lackey: answer sent · resuming…");
    s.shown_message("lackey: done");
    let requests = a.agent.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 3);
    assert!(
        requests[2].prompt.contains("keep it"),
        "{}",
        requests[2].prompt
    );
    text_becomes(s, ASKED_IN, |text| text == COMMENTED);
    a.s.stop();
}

#[test]
fn only_the_lines_sent_as_the_answer_leave_the_code_file() {
    let (holds, open) = gate();
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
        vec![rename_ask(), holds, Step::Finish(0.2)],
        Vec::new(),
        60,
    );
    let s = &a.s;
    text_becomes(s, ASKED_IN, |text| text == with_question());
    question_asked(s);
    s.type_text(ASKED_IN, &with_answer("keep it"));
    s.settle(Duration::from_millis(100));
    s.run_action(ASKED_IN, 4, "lackey: send this answer");
    agent_has_replies(&a, 1);
    // a comment added right under the answer after it was sent is not the answer
    let todo = "    # TODO: rename the table in the next migration\n";
    let with_todo =
        with_answer("keep it").replace("    # keep it\n", &format!("    # keep it\n{todo}"));
    s.type_text(ASKED_IN, &with_todo);
    s.settle(Duration::from_millis(100));
    open.store(true, Ordering::SeqCst);
    s.shown_message("lackey: done");
    let kept = COMMENTED.replace("two hours\n", &format!("two hours\n{todo}"));
    text_becomes(s, ASKED_IN, |text| text == kept);
    a.s.stop();
}

#[test]
fn a_held_answer_whose_task_is_stopped_is_said_not_sent_and_stays_typed() {
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
        vec![rename_ask(), Step::Hang],
        Vec::new(),
        1,
    );
    let s = &a.s;
    agent_has_replies(&a, 1);
    s.type_text(ASKED_IN, &with_answer("keep it"));
    s.settle(Duration::from_millis(100));
    s.run_action(ASKED_IN, 4, "lackey: send this answer");
    s.shown_message("lackey: answer kept · it is sent when the task pauses");
    s.run_action(ASKED_IN, 1, "lackey: Stop this task");
    assert_eq!(
        s.shown_message("lackey: your answer was not sent"),
        "lackey: your answer was not sent · the task ended (stopped) before it paused · it is still where you typed it"
    );
    // the question goes with its task; the words never sent are the person's, and stay
    let kept = COMMENTED.replace("two hours\n", "two hours\n    # keep it\n");
    text_becomes(s, ASKED_IN, |text| text == kept);
    assert_eq!(a.agent.requests.lock().unwrap().len(), 1);
    a.s.stop();
}

#[test]
fn the_question_and_answer_of_a_task_whose_session_is_gone_stay_in_the_file() {
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
        vec![rename_ask(), Step::Finish(0.2)],
        vec![vec![Step::Event(AgentEvent::SessionGone)]],
        1,
    );
    let s = &a.s;
    s.shown_message("lackey: paused with a question");
    s.type_text(ASKED_IN, &with_answer("keep it"));
    s.settle(Duration::from_millis(100));
    s.run_action(ASKED_IN, 4, "lackey: send this answer");
    s.shown_message("lackey: that session is gone · your answer is offered as a new task");
    state_holds(&a.project, s, "tasks.jsonl", r#""note":"session gone""#);
    s.settle(Duration::from_millis(300));
    assert_eq!(
        s.text(ASKED_IN).unwrap(),
        with_answer("keep it"),
        "nothing took the answer: it is not taken out of the file"
    );
    a.s.stop();
}

#[test]
fn a_paused_task_whose_files_are_saved_still_takes_the_answer_typed_under_its_question() {
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
        vec![
            rename_ask(),
            read_whole("README.md"),
            Step::Tool(
                "write_file",
                json!({ "path": "README.md", "text": "# Bookings\n\nNo late cancellations.\n" }),
            ),
            Step::Finish(0.2),
        ],
        vec![vec![Step::Finish(0.3)]],
        1,
    );
    let s = &a.s;
    s.open("README.md");
    s.shown_message("lackey: paused with a question");
    assert!(agent_replies(&a.agent)[2].starts_with("written: README.md"));
    // every file the task wrote is saved while it is paused: it waits on
    s.save("README.md");
    s.settle(Duration::from_millis(200));
    state_holds(&a.project, s, "tasks.jsonl", r#""files_settled":"kept""#);
    question_up(s);
    s.type_text(ASKED_IN, &with_answer("keep it"));
    s.settle(Duration::from_millis(100));
    s.run_action(ASKED_IN, 4, "lackey: send this answer");
    s.shown_message("lackey: answer sent · resuming…");
    s.shown_message("lackey: done");
    let requests = a.agent.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 2);
    assert!(requests[1].prompt.contains("keep it"));
    text_becomes(s, ASKED_IN, |text| text == COMMENTED);
    a.s.stop();
}

/// The demo's step 7.4 in the editor: the task writes two files (unsaved), asks, is answered and
/// resumed, and writes both again. Its own writes still count as seen, though a `Read` would
/// show the disk's older text.
#[test]
fn a_resumed_task_writes_again_over_its_own_unsaved_writes() {
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
        vec![
            read_whole("README.md"),
            Step::Tool(
                "write_file",
                json!({ "path": "README.md", "text": "# Bookings\n\nNo late cancellations.\n" }),
            ),
            Step::Tool(
                "write_file",
                json!({ "path": "src/fee.py", "text": "FEE = 3\n" }),
            ),
            rename_ask(),
            Step::Finish(0.2),
        ],
        vec![vec![
            Step::Tool(
                "write_file",
                json!({ "path": "README.md", "text": "# Bookings\n\nNo cancellations under two hours.\n" }),
            ),
            Step::Tool(
                "write_file",
                json!({ "path": "src/fee.py", "text": "FEE = 4\n" }),
            ),
            Step::Finish(0.3),
        ]],
        1,
    );
    let s = &a.s;
    s.shown_message("lackey: paused with a question");
    question_up(s);
    s.type_text(ASKED_IN, &with_answer("keep it"));
    s.settle(Duration::from_millis(100));
    s.run_action(ASKED_IN, 4, "lackey: send this answer");
    s.shown_message("lackey: answer sent · resuming…");
    s.shown_message("lackey: done");
    let replies = agent_replies(&a.agent);
    let resumed = &replies[replies.len() - 2..];
    assert_eq!(
        resumed,
        [
            "written: README.md (in the editor, unsaved)",
            "written: src/fee.py (in the editor, unsaved)"
        ],
        "{replies:?}"
    );
    assert_eq!(
        s.text("README.md").as_deref(),
        Some("# Bookings\n\nNo cancellations under two hours.\n")
    );
    a.s.stop();
}

/// lackey's own question placed under the instruction is no edit the agent has to read again:
/// it had read the file whole, so after the question it may still write over it.
#[test]
fn after_lackey_places_its_question_the_agent_may_still_write_the_file_it_read() {
    let written = with_question().replace(
        "    delete(booking_id)\n",
        "    refuse_late(booking_id)\n    delete(booking_id)\n",
    );
    let agent = Arc::new(ScriptedAgent::playing(vec![
        read_whole(ASKED_IN),
        rename_ask(),
        Step::Tool("write_file", json!({ "path": ASKED_IN, "text": written })),
        Step::Finish(0.2),
    ]));
    let project = TempProject::with(&[
        (
            ASKED_IN,
            "def handle(booking_id):\n    delete(booking_id)\n",
        ),
        (
            ".sorcerer/config.toml",
            "[lackey]\nask_timeout_seconds = 1\n",
        ),
    ]);
    let s = served(
        &project.root,
        Doubles {
            agent: agent.clone(),
            decider: Some(Arc::new(
                StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
            )),
            researcher: None,
        },
    );
    s.open(ASKED_IN);
    s.settle(Duration::from_millis(100));
    s.type_text(ASKED_IN, COMMENTED);
    s.save(ASKED_IN);
    s.marks_until(ASKED_IN, |marks| !marks.is_empty());
    s.run_action(ASKED_IN, 2, "lackey: do this");
    s.shown_message("lackey: paused with a question");
    let replies = agent_replies(&agent);
    assert_eq!(
        replies[2],
        format!("written: {ASKED_IN} (in the editor, unsaved)"),
        "{replies:?}"
    );
    s.stop();
}

#[test]
fn the_sent_answer_leaves_the_code_file_even_when_the_agent_dropped_the_question_line() {
    // the agent rewrites the file with the answer comment kept and the question gone
    let kept_answer = COMMENTED.replace("two hours\n", "two hours\n    # keep it\n");
    let rewrite = || {
        Step::Tool(
            "write_file",
            json!({ "path": ASKED_IN, "text": kept_answer }),
        )
    };
    // the same as one edit of the buffer: the question line taken out
    let drop_the_question = || {
        Step::Tool(
            "edit_file",
            json!({ "path": ASKED_IN, "old": "    # lackey asks: Rename the table too?\n", "new": "" }),
        )
    };
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
        // the hook after the ask moves the agent's look; the write is refused (the buffer is
        // unsaved, and the agent never read it whole), the edit of the buffer lands
        vec![
            rename_ask(),
            Step::Hook,
            rewrite(),
            drop_the_question(),
            Step::Finish(0.2),
        ],
        Vec::new(),
        60,
    );
    let s = &a.s;
    text_becomes(s, ASKED_IN, |text| text == with_question());
    question_asked(s);
    s.type_text(ASKED_IN, &with_answer("keep it"));
    s.settle(Duration::from_millis(100));
    s.run_action(ASKED_IN, 4, "lackey: send this answer");
    s.shown_message("lackey: done");
    let replies = agent_replies(&a.agent);
    // the answer typed under the question is no edit of the person's for the agent to keep
    assert!(!replies[1].contains("keep it"), "{replies:?}");
    assert!(replies[3].starts_with("written: "), "{replies:?}");
    text_becomes(s, ASKED_IN, |text| text == COMMENTED);
    a.s.stop();
}

#[test]
fn what_lackey_adds_to_the_note_under_an_open_question_is_not_sent_as_the_answer() {
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.1),
        vec![
            Step::Tool("ask", json!({ "question": "How to migrate the table?" })),
            Step::Tool(
                "note",
                json!({ "title": "Done so far", "text": "Eleven files are renamed." }),
            ),
            Step::Finish(0.2),
        ],
        vec![vec![Step::Finish(0.3)]],
        1,
    );
    let s = &a.s;
    let first = s.notification("sorcerer/note");
    let note_path = path_of(&first["uri"]);
    let note_file = note_path
        .strip_prefix(&s.root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/");
    s.shown_message("lackey: paused with a question");
    let written = std::fs::read_to_string(&note_path).unwrap();
    let asked_at = written.find("## lackey asks").unwrap();
    assert!(
        written[asked_at..].contains("## Done so far\n\nEleven files are renamed."),
        "the report is under the question: {written}"
    );
    s.open(&note_file);
    s.settle(Duration::from_millis(100));
    // with only lackey's report under the question, there is nothing to send
    let last = written.lines().count() as u32;
    assert!(
        !s.titles(&note_file, last)
            .contains(&"lackey: send this answer".to_string())
    );
    s.type_text(&note_file, &format!("{written}\nIn two steps.\n"));
    s.settle(Duration::from_millis(100));
    s.run_action(&note_file, last + 2, "lackey: send this answer");
    s.shown_message("lackey: answer sent · resuming…");
    s.shown_message("lackey: done");
    let requests = a.agent.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 2);
    assert!(
        requests[1].prompt.contains("In two steps."),
        "{}",
        requests[1].prompt
    );
    assert!(
        !requests[1].prompt.contains("Eleven files are renamed"),
        "only the person's lines are the answer: {}",
        requests[1].prompt
    );
    a.s.stop();
}

#[test]
fn a_questions_lines_and_the_answer_under_it_offer_no_new_task() {
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
        vec![rename_ask(), Step::Finish(0.2)],
        Vec::new(),
        1,
    );
    let s = &a.s;
    s.shown_message("lackey: paused with a question");
    s.type_text(
        ASKED_IN,
        &with_answer("keep it, and add a TODO to rename it"),
    );
    s.save(ASKED_IN);
    // the save has the comment read again, the answer in it: its lines are the question's
    // talk, never triaged (slice 9), so no task is offered there, and the do-this key on the
    // answer sends the answer
    s.settle(Duration::from_millis(500));
    assert!(
        s.titles(ASKED_IN, 4)
            .contains(&"lackey: send this answer".to_string())
    );
    for line in [3, 4] {
        let titles = s.titles(ASKED_IN, line);
        assert!(
            !titles
                .iter()
                .any(|title| title.starts_with("lackey: do this")),
            "line {line}: {titles:?}"
        );
    }
    assert!(
        s.titles(ASKED_IN, 4)
            .contains(&"lackey: send this answer".to_string())
    );
    let dismisses = s.titles(ASKED_IN, 3);
    let dismisses = dismisses.iter().filter(|title| *title == "lackey: Dismiss");
    assert_eq!(dismisses.count(), 1, "the question's own");
    a.s.stop();
}

#[test]
fn an_open_question_goes_to_the_tasks_note_and_the_text_after_it_is_the_answer() {
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.1),
        vec![
            Step::Tool(
                "ask",
                json!({ "question": "How should the migration handle the twelve foreign keys?" }),
            ),
            Step::Finish(0.2),
        ],
        Vec::new(),
        60,
    );
    let s = &a.s;
    let note = s.notification("sorcerer/note");
    let note_path = path_of(&note["uri"]);
    let note_file = note_path
        .strip_prefix(&s.root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/");
    assert!(
        note_file.ends_with("-refuse-cancellations-under-two-hours.md"),
        "{note_file}"
    );
    let written = std::fs::read_to_string(&note_path).unwrap();
    assert!(
        written.ends_with(
            "## lackey asks\n\nHow should the migration handle the twelve foreign keys?\n"
        ),
        "{written}"
    );
    assert_eq!(
        s.text(ASKED_IN).as_deref(),
        Some(COMMENTED),
        "the code is left alone"
    );
    question_asked(s);
    s.open(&note_file);
    s.type_text(
        &note_file,
        &format!("{written}\nIn two steps.\n\nFirst the table, then the keys.\n"),
    );
    s.settle(Duration::from_millis(100));
    let line = written.lines().count() as u32;
    s.run_action(&note_file, line, "lackey: send this answer");
    s.shown_message("lackey: done");
    assert_eq!(
        agent_replies(&a.agent)[0],
        "the person answered: In two steps.\n\nFirst the table, then the keys."
    );
    let kept = s.text(&note_file).unwrap();
    assert!(
        kept.contains("First the table"),
        "a note keeps both (R10): {kept}"
    );
    a.s.stop();
}

#[test]
fn a_second_question_of_the_task_is_added_to_the_same_note() {
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.1),
        vec![
            Step::Tool("ask", json!({ "question": "How to migrate the table?" })),
            Step::Tool("ask", json!({ "question": "And the foreign keys?" })),
            Step::Finish(0.2),
        ],
        Vec::new(),
        60,
    );
    let s = &a.s;
    let first = s.notification("sorcerer/note");
    let note_path = path_of(&first["uri"]);
    let note_file = note_path
        .strip_prefix(&s.root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/");
    let written = std::fs::read_to_string(&note_path).unwrap();
    question_asked(s);
    s.open(&note_file);
    s.type_text(&note_file, &format!("{written}\nIn two steps.\n"));
    s.settle(Duration::from_millis(100));
    let line = written.lines().count() as u32;
    s.run_action(&note_file, line, "lackey: send this answer");
    // the later question joins the note, under the first one's answer
    let second = s.notification("sorcerer/note");
    assert_eq!(first["uri"], second["uri"]);
    let note = text_becomes(s, &note_file, |text| {
        text.matches("## lackey asks").count() == 2
    });
    question_asked(s);
    assert!(
        note.contains("How to migrate the table?\n\nIn two steps.")
            && note.trim_end().ends_with("And the foreign keys?"),
        "{note}"
    );
    s.type_text(
        &note_file,
        &format!("{}\n\nBoth at once.\n", note.trim_end()),
    );
    s.settle(Duration::from_millis(100));
    let last = note.trim_end().lines().count() as u32 + 2;
    s.run_action(&note_file, last, "lackey: send this answer");
    s.shown_message("lackey: done");
    // each answer went to its own question
    assert_eq!(
        agent_replies(&a.agent),
        [
            "the person answered: In two steps.",
            "the person answered: Both at once."
        ]
    );
    a.s.stop();
}

#[test]
fn with_no_jev_the_question_waits_on_its_mark_with_both_actions() {
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9),
        vec![rename_ask(), Step::Finish(0.2)],
        Vec::new(),
        60,
    );
    let s = &a.s;
    let marks = s.marks_until(ASKED_IN, |marks| {
        marks.iter().any(|mark| {
            mark.message
                .starts_with("lackey asks: Rename the table too?")
        })
    });
    let waits = marks
        .iter()
        .find(|mark| mark.message.starts_with("lackey asks:"))
        .unwrap();
    assert_eq!(waits.range.start.line, 1, "on the instruction's line");
    assert_eq!(
        s.text(ASKED_IN).as_deref(),
        Some(COMMENTED),
        "nothing placed (R6)"
    );
    let titles = s.titles(ASKED_IN, 2);
    for title in [
        "lackey: Put inline",
        "lackey: Move to a note",
        "lackey: answer \"keep it\"",
    ] {
        assert!(titles.contains(&title.to_string()), "{title} in {titles:?}");
    }
    s.run_action(ASKED_IN, 2, "lackey: Put inline");
    text_becomes(s, ASKED_IN, |text| text == with_question());
    s.run_action(ASKED_IN, 3, "lackey: answer \"keep it\"");
    s.shown_message("lackey: done");
    a.s.stop();
}

#[test]
fn go_to_lackeys_question_shows_its_line_from_another_file() {
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
        vec![rename_ask(), Step::Finish(0.2)],
        Vec::new(),
        60,
    );
    let s = &a.s;
    text_becomes(s, ASKED_IN, |text| text == with_question());
    question_up(s);
    s.open("README.md");
    s.settle(Duration::from_millis(100));
    s.run_action("README.md", 1, "lackey: Go to lackey's question");
    let shown = s
        .wait_for(
            WAIT,
            |m| matches!(m, lsp_server::Message::Request(r) if r.method == "window/showDocument"),
        )
        .expect("a document is shown");
    let lsp_server::Message::Request(shown) = shown else {
        unreachable!()
    };
    assert_eq!(shown.params["uri"], s.uri(ASKED_IN));
    assert_eq!(shown.params["takeFocus"], true);
    assert_eq!(shown.params["selection"]["start"]["line"], 3);
    assert_eq!(shown.params["selection"]["start"]["character"], 6);
    text_becomes(s, ASKED_IN, |text| text == with_answer(""));
    a.s.stop();
}

#[test]
fn the_task_state_carries_the_open_question() {
    let a = asking_handling(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
        vec![rename_ask(), Step::Finish(0.2)],
        Vec::new(),
        60,
        &["sorcerer/note", "sorcerer/task"],
    );
    let s = &a.s;
    text_becomes(s, ASKED_IN, |text| text == with_question());
    question_up(s);
    let view = task_state(s);
    assert_eq!(view["question"]["text"], "Rename the table too?", "{view}");
    assert_eq!(view["question"]["uri"], s.uri(ASKED_IN));
    assert_eq!(view["question"]["line"], 2);
    assert_eq!(view["question"]["inNote"], false);
    assert_eq!(view["standing"], "waitingForAnswer");
    s.run_action(ASKED_IN, 3, "lackey: answer \"keep it\"");
    s.shown_message("lackey: done");
    a.s.stop();
}

#[test]
fn dismissing_the_question_ends_the_task_done() {
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9).placing(0.9),
        vec![rename_ask(), Step::Finish(0.2)],
        Vec::new(),
        1,
    );
    let s = &a.s;
    s.shown_message("lackey: paused with a question");
    text_becomes(s, ASKED_IN, |text| text == with_question());
    s.run_action(ASKED_IN, 3, "lackey: Dismiss");
    s.shown_message("lackey: question dismissed");
    state_holds(&a.project, s, "tasks.jsonl", r#""state":"done""#);
    text_becomes(s, ASKED_IN, |text| text == COMMENTED);
    a.s.stop();
}

#[test]
fn a_final_text_that_asks_is_placed_even_after_a_write() {
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9)
            .placing(0.9)
            .sorting("question"),
        vec![
            Step::Tool(
                "write_file",
                json!({ "path": "README.md", "text": "# Bookings\n\nLate cancellations are refused.\n" }),
            ),
            Step::Event(AgentEvent::Finished(
                lackey::domain::agent_event::Finished {
                    cost: Some(lackey::domain::session_spend::CostReported::WholeSession(
                        0.3,
                    )),
                    session_id: Some("s1".into()),
                    is_error: false,
                    text: "Refused. Should one hour be the cut?".into(),
                    turns: 2,
                },
            )),
        ],
        Vec::new(),
        60,
    );
    let s = &a.s;
    s.shown_message("lackey: paused with a question");
    text_becomes(s, ASKED_IN, |text| {
        text.contains("    # lackey asks: Refused. Should one hour be the cut?\n")
    });
    state_holds(&a.project, s, "tasks.jsonl", r#""state":"waiting""#);
    a.s.stop();
}

/// A Jev whose every request is over what it can read.
struct TooLargeJev;

impl sorcerer_models::ports::decider::Decider for TooLargeJev {
    fn ask(
        &self,
        _: &[sorcerer_models::domain::decide::Question],
        _: &sorcerer_core::Cancel,
    ) -> sorcerer_models::Result<Vec<sorcerer_models::domain::decide::Weighed>> {
        Err(sorcerer_models::Error::TooLong {
            provider: "jev".into(),
            why: "the request is larger than Jev can read, even with the long context".into(),
        })
    }
}

#[test]
fn a_file_and_branch_larger_than_jev_can_read_are_told_once_per_session_naming_the_file() {
    let project = TempProject::with(&[(FILE, BEFORE)]);
    let s = served(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::default()),
            decider: Some(Arc::new(TooLargeJev)),
            researcher: None,
        },
    );
    s.open(FILE);
    s.type_text(FILE, &with_claim());
    assert_eq!(
        s.shown_message("lackey: src/cancel_booking.py and"),
        "lackey: src/cancel_booking.py and this branch's changes are larger than Jev can read together; no offers in src/cancel_booking.py until one of them is smaller"
    );
    s.type_text(FILE, &with_claim().replace("two hours", "three hours"));
    s.settle(Duration::from_millis(300));
    assert_eq!(
        s.shown_count("lackey: src/cancel_booking.py and"),
        0,
        "told once"
    );
    s.stop();
}

/// 2026-12-04: saving every file of a task that waits on its question recorded it `kept`, so its
/// answer could no longer resume it and its question was lost. Saving keeps the files; the task
/// waits on, and only an answer, a dismiss or a stop ends the wait.
#[test]
fn a_waiting_task_whose_files_are_all_saved_is_still_answered_and_resumed() {
    use lackey::adapters::jsonl_task_store::JsonlTaskStore;
    use lackey::adapters::task_runner::TaskRunner;
    use lackey::domain::task::{FilesSettled, OpenQuestion, TaskRecord, TaskState};
    use lackey::ports::agent::{Session, SessionId};
    use lackey::ports::task_store::TaskStore;
    use lackey::usecases::run_task::ResumeOrder;
    use support::RecordingEditor;

    let project = TempProject::with(&[(FILE, BEFORE)]);
    let agent = Arc::new(
        ScriptedAgent::playing(vec![
            // the instruction is unsaved: the first write is refused with the buffer
            edit_to_after(),
            Step::Finish(0.1),
        ])
        .then(vec![Step::Finish(0.1)]),
    );
    let s = served(
        &project.root,
        Doubles {
            agent: agent.clone(),
            decider: Some(Arc::new(StubJev::saying("instruction", 0.9, 0.9))),
            researcher: None,
        },
    );
    s.open(FILE);
    s.settle(Duration::from_millis(100));
    s.type_text(FILE, &with_claim());
    s.marks_until(FILE, |marks| {
        marks.iter().any(|m| m.message.starts_with("I can do this"))
    });
    s.run_action(FILE, 5, "lackey: do this");
    s.shown_message("lackey: done");
    s.marks_until(FILE, |marks| {
        marks.iter().any(|m| m.message.starts_with("\u{2726}"))
    });

    // the turn ended with a question nobody answered yet: the task waits on it
    let store = JsonlTaskStore::at(project.root.join(".sorcerer/state/lackey/tasks.jsonl"));
    let ended = store.read().unwrap().tasks.pop().unwrap();
    let waiting = TaskRecord {
        state: TaskState::Waiting,
        question: Some(OpenQuestion {
            id: "q1".into(),
            text: "Refuse at two hours, or at one?".into(),
            options: Vec::new(),
            default: None,
            placed: Default::default(),
        }),
        ..ended
    };
    store.append(&waiting).unwrap();

    s.save(FILE);
    s.marks_until(FILE, |marks| {
        !marks.iter().any(|m| m.message.starts_with("\u{2726}"))
    });
    // its marks are gone, but the editor still shows it waiting for its answer
    let view = task_state(&s);
    assert_eq!(
        (view["state"].as_str(), view["standing"].as_str()),
        (Some("waiting"), Some("waitingForAnswer"))
    );
    assert_eq!(view["files"][0]["saved"], "saved");
    // and with its question, though nobody waits on the line any more: the task buffer says it
    assert_eq!(view["question"]["text"], "Refuse at two hours, or at one?");
    let lines = || {
        std::fs::read_to_string(project.root.join(".sorcerer/state/lackey/tasks.jsonl"))
            .unwrap()
            .lines()
            .count()
    };
    let before_second_save = lines();
    s.save(FILE);
    s.settle(Duration::from_millis(200));
    s.stop();
    assert_eq!(
        lines(),
        before_second_save,
        "a second save records nothing more"
    );
    let saved = store.read().unwrap().tasks.pop().unwrap();
    assert_eq!(saved.state, TaskState::Waiting);
    assert_eq!(saved.question, waiting.question);
    assert_eq!(saved.files_settled, Some(FilesSettled::Kept));

    let runner =
        TaskRunner::open(project.deps(Arc::new(RecordingEditor::at(&project.root)), agent.clone()))
            .unwrap();
    let resumed = runner
        .answer(&ResumeOrder {
            task: saved.id.clone(),
            answer: "at two hours".into(),
            edits_since: None,
        })
        .unwrap();
    // the resumed run wrote nothing more, so its end keeps the files saved while it waited
    assert_eq!(resumed.state, TaskState::Kept);
    assert_eq!(
        agent.requests.lock().unwrap()[1].session,
        Session::Resumed(SessionId::parse("s1").unwrap())
    );
}

// Continuing a finished task (design 2.6, R12): Jev says whether a new instruction written where
// a task finished carries it on; the offer then resumes that task's session, with *as a new
// task* beside it. Text written away from an open question that Jev takes for its answer is
// offered as the answer, never sent; what is typed under the question is never triaged.

/// `COMMENTED` with a second instruction on line 4.
const FOLLOW_UP: &str = "def handle(booking_id):\n    # refuse cancellations under two hours\n    delete(booking_id)\n    # and log each refusal\n";

/// A task asked in `COMMENTED` has run (its agent plays `first`) and is done; the agent plays
/// `next` on its next run.
fn finished_task(jev: Option<StubJev>, first: Vec<Step>, next: Vec<Step>) -> Asking {
    let project = TempProject::with(&[(
        ASKED_IN,
        "def handle(booking_id):\n    delete(booking_id)\n",
    )]);
    let agent = Arc::new(ScriptedAgent::playing(first).then(next));
    let s = served(
        &project.root,
        Doubles {
            agent: agent.clone(),
            decider: jev
                .map(|jev| Arc::new(jev) as Arc<dyn sorcerer_models::ports::decider::Decider>),
            researcher: None,
        },
    );
    s.open(ASKED_IN);
    s.settle(Duration::from_millis(100));
    s.type_text(ASKED_IN, COMMENTED);
    s.marks_until(ASKED_IN, |marks| !marks.is_empty());
    s.run_action(ASKED_IN, 2, "lackey: do this");
    s.shown_message("lackey: done");
    Asking { project, s, agent }
}

/// The last record of each task in `tasks.jsonl`, oldest first.
fn task_records(project: &TempProject) -> Vec<serde_json::Value> {
    let mut last: Vec<serde_json::Value> = Vec::new();
    for line in project.state("tasks.jsonl").lines() {
        let record: serde_json::Value = serde_json::from_str(line).unwrap();
        match last.iter_mut().find(|known| known["id"] == record["id"]) {
            Some(known) => *known = record,
            None => last.push(record),
        }
    }
    last
}

#[test]
fn an_instruction_jev_says_continues_is_offered_as_a_resume() {
    let jev = StubJev::saying("instruction", 0.9, 0.9).continuing(0.8);
    let a = finished_task(
        Some(jev),
        vec![Step::Finish(1.71)],
        vec![Step::Finish(2.21)],
    );
    let s = &a.s;
    s.type_text(ASKED_IN, FOLLOW_UP);
    let marks = s.marks_until(ASKED_IN, |marks| {
        marks.iter().any(|mark| mark.message.contains("continues"))
    });
    let mark = marks
        .iter()
        .find(|mark| mark.range.start.line == 3)
        .unwrap();
    assert_eq!(
        mark.message.lines().next().unwrap(),
        "I can do this: \u{201c}and log each refusal\u{201d} \u{b7} continues \u{201c}refuse cancellations under two hours\u{201d}"
    );
    let titles = s.titles(ASKED_IN, 4);
    assert_eq!(
        titles[0],
        "lackey: do this: \u{201c}and log each refusal\u{201d} \u{b7} continues \u{201c}refuse cancellations under two hours\u{201d}",
        "{titles:?}"
    );
    assert!(
        titles[1].starts_with("lackey: do this as a new task: "),
        "{titles:?}"
    );
    s.run_action(ASKED_IN, 4, "lackey: do this: ");
    s.shown_message("lackey: done \u{b7} and log each refusal");
    let requests = a.agent.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests[1].session,
        lackey::ports::agent::Session::Resumed(
            lackey::ports::agent::SessionId::parse("s1").unwrap()
        )
    );
    assert!(requests[1].prompt.contains("and log each refusal"));
    let records = task_records(&a.project);
    assert_eq!(records.len(), 2, "{records:?}");
    assert_eq!(records[1]["continues"], records[0]["id"]);
    assert_eq!(records[1]["instruction"], "# and log each refusal");
    a.s.stop();
}

/// Claude Code deletes old sessions. A continue on one that is gone runs nothing, says so, and
/// leaves *as a new task* on the line; a second try does not start the agent again.
#[test]
fn a_continue_on_a_session_that_is_gone_says_so_and_as_a_new_task_stays_on_the_line() {
    let jev = StubJev::saying("instruction", 0.9, 0.9).continuing(0.8);
    let a = finished_task(
        Some(jev),
        vec![Step::Finish(0.2)],
        vec![Step::Event(AgentEvent::SessionGone)],
    );
    let s = &a.s;
    s.type_text(ASKED_IN, FOLLOW_UP);
    s.marks_until(ASKED_IN, |marks| {
        marks.iter().any(|mark| mark.message.contains("continues"))
    });
    s.run_action(ASKED_IN, 4, "lackey: do this: ");
    s.shown_message(
        "lackey: the earlier task could not be continued (its session is gone) \u{b7} nothing was spent \u{b7} do this as a new task",
    );
    let records = task_records(&a.project);
    assert_eq!(records[1]["state"], "failed", "{records:?}");
    assert_eq!(records[1]["cost_usd"], 0.0, "{records:?}");
    let titles = s.titles(ASKED_IN, 4);
    assert!(
        titles
            .iter()
            .any(|title| title.starts_with("lackey: do this as a new task")),
        "{titles:?}"
    );
    s.run_action(ASKED_IN, 4, "lackey: do this: ");
    let refused = s.shown_message("lackey: task ");
    assert!(
        refused.ends_with("cannot be continued \u{b7} do this as a new task"),
        "{refused}"
    );
    assert_eq!(a.agent.requests.lock().unwrap().len(), 2);
    a.s.stop();
}

/// Only the latest task asked in the file can be continued (R4). The instruction after a task
/// that failed is offered as a new task, though Jev would say it carries on the finished task
/// before: that task is not reached back for.
#[test]
fn after_a_task_that_failed_an_instruction_is_offered_only_as_a_new_task() {
    let jev = StubJev::saying("instruction", 0.9, 0.9).continuing(0.8);
    let a = finished_task(Some(jev), vec![Step::Finish(0.2)], Vec::new());
    let s = &a.s;
    s.type_text(ASKED_IN, FOLLOW_UP);
    s.marks_until(ASKED_IN, |marks| {
        marks.iter().any(|mark| mark.message.contains("continues"))
    });
    s.run_action(ASKED_IN, 4, "lackey: do this as a new task");
    let ended = s.shown_message("lackey: ");
    state_holds(&a.project, s, "tasks.jsonl", r#""state":"failed""#);
    let records = task_records(&a.project);
    assert_eq!(records[1]["state"], "failed", "{ended} {records:?}");

    s.type_text(
        ASKED_IN,
        &format!("{FOLLOW_UP}    save(booking_id)\n    # and email the owner\n"),
    );
    let marks = s.marks_until(ASKED_IN, |marks| {
        marks.iter().any(|mark| mark.range.start.line == 5)
    });
    let mark = marks
        .iter()
        .find(|mark| mark.range.start.line == 5)
        .unwrap();
    assert!(!mark.message.contains("continues"), "{marks:?}");
    let titles = s.titles(ASKED_IN, 6);
    let offers: Vec<&String> = titles
        .iter()
        .filter(|title| title.starts_with("lackey: do this"))
        .collect();
    assert_eq!(offers.len(), 1, "{titles:?}");
    assert!(offers[0].starts_with("lackey: do this: "), "{titles:?}");
    a.s.stop();
}

#[test]
fn an_instruction_jev_says_is_new_work_is_offered_as_always() {
    let jev = StubJev::saying("instruction", 0.9, 0.9).continuing(0.1);
    let a = finished_task(Some(jev), vec![Step::Finish(0.2)], vec![Step::Finish(0.3)]);
    let s = &a.s;
    s.type_text(ASKED_IN, FOLLOW_UP);
    s.marks_until(ASKED_IN, |marks| {
        marks.iter().any(|mark| mark.range.start.line == 3)
    });
    let titles = s.titles(ASKED_IN, 4);
    let offers: Vec<&String> = titles
        .iter()
        .filter(|title| title.starts_with("lackey: do this"))
        .collect();
    assert_eq!(offers.len(), 1, "{titles:?}");
    assert!(offers[0].starts_with("lackey: do this: "), "{titles:?}");
    s.run_action(ASKED_IN, 4, "lackey: do this");
    s.shown_message("lackey: done \u{b7} and log each refusal");
    let requests = a.agent.requests.lock().unwrap().clone();
    assert_eq!(requests[1].session, lackey::ports::agent::Session::New);
    a.s.stop();
}

#[test]
fn with_no_jev_an_instruction_where_a_task_finished_is_offered_only_as_a_new_task() {
    // with no Jev only a stub is an instruction (by rule), and nothing decides in Jev's place
    const CART: &str = "src/cart.py";
    const TAX: &str = "def total(cart):\n    return 1\n\n\ndef tax(cart):\n    pass\n";
    let project = TempProject::with(&[(CART, "def total(cart):\n    return 1\n")]);
    let agent =
        Arc::new(ScriptedAgent::playing(vec![Step::Finish(0.2)]).then(vec![Step::Finish(0.3)]));
    let s = served(
        &project.root,
        Doubles {
            agent: agent.clone(),
            decider: None,
            researcher: None,
        },
    );
    s.open(CART);
    s.settle(Duration::from_millis(100));
    s.type_text(CART, TAX);
    s.marks_until(CART, |marks| !marks.is_empty());
    s.run_action(CART, 5, "lackey: do this");
    s.shown_message("lackey: done");
    s.type_text(CART, &format!("{TAX}\n\ndef discount(cart):\n    pass\n"));
    let marks = s.marks_until(CART, |marks| {
        marks.iter().any(|mark| mark.range.start.line == 8)
    });
    let mark = marks
        .iter()
        .find(|mark| mark.range.start.line == 8)
        .unwrap();
    assert!(
        mark.message
            .lines()
            .next()
            .unwrap()
            .ends_with("\u{b7} continuing needs Jev"),
        "{marks:?}"
    );
    let titles = s.titles(CART, 9);
    let offers: Vec<&String> = titles
        .iter()
        .filter(|title| title.starts_with("lackey: do this"))
        .collect();
    assert_eq!(offers.len(), 1, "{titles:?}");
    assert!(
        offers[0].starts_with("lackey: do this as a new task: ")
            && offers[0].ends_with("\u{b7} continuing needs Jev"),
        "{titles:?}"
    );
    s.run_action(CART, 9, "lackey: do this as a new task");
    let deadline = Instant::now() + WAIT;
    while agent.requests.lock().unwrap().len() < 2 {
        assert!(Instant::now() < deadline, "the new task never started");
        s.settle(Duration::from_millis(50));
    }
    let requests = agent.requests.lock().unwrap().clone();
    assert_eq!(requests[1].session, lackey::ports::agent::Session::New);
    s.stop();
}

#[test]
fn an_answer_typed_elsewhere_is_offered_never_sent() {
    let a = asking(
        StubJev::saying("instruction", 0.9, 0.9)
            .placing(0.0)
            .taking_as_answer(0.8),
        vec![rename_ask(), Step::Finish(0.2)],
        vec![vec![Step::Finish(0.3)]],
        1,
    );
    let s = &a.s;
    s.shown_message("lackey: paused with a question");
    // the question is in the task's note; the person answers under the instruction instead
    let elsewhere = format!("{COMMENTED}    # keep the table as it is\n");
    s.type_text(ASKED_IN, &elsewhere);
    let marks = s.marks_until(ASKED_IN, |marks| {
        marks
            .iter()
            .any(|mark| mark.message.starts_with("this reads as your answer"))
    });
    let mark = marks
        .iter()
        .find(|mark| mark.message.starts_with("this reads as your answer"))
        .unwrap();
    assert_eq!(mark.range.start.line, 3, "{marks:?}");
    let titles = s.titles(ASKED_IN, 4);
    assert!(
        titles.contains(
            &"lackey: send this as your answer to \u{201c}Rename the table too?\u{201d}"
                .to_string()
        ),
        "{titles:?}"
    );
    assert!(
        !titles
            .iter()
            .any(|title| title.starts_with("lackey: do this")),
        "{titles:?}"
    );
    // saving sends nothing, and nothing is sent unasked
    s.save(ASKED_IN);
    s.settle(Duration::from_millis(500));
    assert_eq!(a.agent.requests.lock().unwrap().len(), 1);
    s.run_action(ASKED_IN, 4, "lackey: send this as your answer");
    s.shown_message("lackey: answer sent \u{b7} resuming\u{2026}");
    s.shown_message("lackey: done");
    let requests = a.agent.requests.lock().unwrap().clone();
    assert_eq!(requests.len(), 2);
    assert!(requests[1].prompt.contains("keep the table as it is"));
    // Jev also called the answer an instruction: once it is sent and its question is closed,
    // its line carries no offer, so the do-this key cannot start a task with the answer
    let marks = s.marks_until(ASKED_IN, |marks| {
        !marks
            .iter()
            .any(|mark| mark.message.starts_with("this reads as your answer"))
    });
    assert!(
        !marks
            .iter()
            .any(|mark| mark.message.starts_with("I can do this")),
        "{marks:?}"
    );
    let titles = s.titles(ASKED_IN, 4);
    assert!(
        !titles
            .iter()
            .any(|title| title.starts_with("lackey: do this")),
        "{titles:?}"
    );
    a.s.stop();
}

#[test]
fn an_answer_typed_under_its_question_is_never_triaged() {
    let jev = Arc::new(StubJev::saying("instruction", 0.9, 0.9).placing(0.9));
    let config = "[lackey]\nask_timeout_seconds = 1\n";
    let project = TempProject::with(&[
        (
            ASKED_IN,
            "def handle(booking_id):\n    delete(booking_id)\n",
        ),
        (".sorcerer/config.toml", config),
    ]);
    let agent = Arc::new(
        ScriptedAgent::playing(vec![rename_ask(), Step::Finish(0.2)]).then(vec![Step::Finish(0.3)]),
    );
    let s = served(
        &project.root,
        Doubles {
            agent: agent.clone(),
            decider: Some(jev.clone()),
            researcher: None,
        },
    );
    s.open(ASKED_IN);
    s.settle(Duration::from_millis(100));
    s.type_text(ASKED_IN, COMMENTED);
    s.marks_until(ASKED_IN, |marks| !marks.is_empty());
    s.run_action(ASKED_IN, 2, "lackey: do this");
    s.shown_message("lackey: paused with a question");
    question_up(&s);
    s.type_text(ASKED_IN, &with_answer("keep it"));
    s.settle(Duration::from_millis(500));
    let read_by_jev: Vec<String> = jev
        .asked_of_kind("kind")
        .iter()
        .map(|question| question.context[0].1.clone())
        .collect();
    assert!(
        !read_by_jev.iter().any(|text| text.contains("keep it")),
        "{read_by_jev:?}"
    );
    s.stop();
}
