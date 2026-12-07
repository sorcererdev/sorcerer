//! spellbook's language server, driven over an in-memory connection by a small editor that keeps
//! its own buffers and answers what the server asks it.
mod support;

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use lsp_server::{Connection, Message, Notification, Request, RequestId, Response};
use lsp_types::Diagnostic;
use serde_json::{Value, json};
use sorcerer_core::adapters::platform::paths::canonical;
use sorcerer_core::adapters::trust_list::TrustList;
use sorcerer_lsp::uri_of;
use spellbook::adapters::lsp::{ServerConfig, serve};
use spellbook::domain::record::OpenHole;
use spellbook::domain::step_status::Trusted;
use spellbook::ports::clock::Clock;
use spellbook::ports::holes_store::HolesStore;
use spellbook::ports::sequences::Sequences;
use spellbook::usecases::sequence_status::sequence_status;
use support::{
    CATALOG_EXERCISE_PATH, CATALOG_EXERCISE_RS, CLOSE_TABLE_PATH, CLOSE_TABLE_TEST,
    CLOSE_TABLE_TEST_PATH, EXERCISE_REPO_PATH, PEEK_FILE, PlanRig, ROWS_PATH, ROWS_RS, STOW_FILE,
    TEMPLATE_PATH, TWO_ROOTS_PATH, TWO_ROOTS_RS, VERB_TXT, VERBS_TOML, WORKOUT_RECORD,
    WORKOUT_RECORD_PATH, WORKOUT_RS, WORKOUT_TEST_FILE, bistro_project, bistro_rs_project,
    bistro_rs_with_regions, bistro_with_listing, bistro_with_the_fix, kept_project, model_project,
    model_project_with_begin, model_project_with_hand_stash, model_project_with_hundreds_of_roots,
    model_project_with_peek, model_project_with_stash, model_project_with_stow,
    model_project_with_verbs, stash_checked_by, test_cache, use_corpus_rules, vendored_project,
    wired_at, workout_record_with, write_file, write_generator,
};
use tempfile::TempDir;

/// How long a test waits for something the server must send.
const WAIT: Duration = Duration::from_secs(20);
/// How long a test watches for something the server must not send.
const QUIET: Duration = Duration::from_millis(300);

/// A clock the test moves.
struct TestClock(Mutex<DateTime<Utc>>);

impl Clock for TestClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap()
    }
}

/// The editor's end of a server running on a thread.
struct Served {
    editor: Connection,
    root: PathBuf,
    server: Option<JoinHandle<()>>,
    inbox: RefCell<VecDeque<Message>>,
    requests_sent: Cell<i32>,
    clock: Arc<TestClock>,
    trust: TrustList,
    /// What the server answered to `initialize`.
    handshake: RefCell<Value>,
    _trust_home: TempDir,
}

fn served(dir: &Path) -> Served {
    served_with(
        dir,
        json!({ "window": { "showDocument": { "support": true } } }),
    )
}

/// A server for an editor that applies the edits the server sends, tied to versions.
fn served_editing(dir: &Path) -> Served {
    served_with(
        dir,
        json!({ "window": { "showDocument": { "support": true } },
                "workspace": { "applyEdit": true,
                               "workspaceEdit": { "documentChanges": true } } }),
    )
}

fn served_with(dir: &Path, capabilities: Value) -> Served {
    served_with_options(dir, capabilities, Value::Null)
}

/// A server for an editor that sent these `initializationOptions` (the notifications it
/// handles).
fn served_with_options(dir: &Path, capabilities: Value, options: Value) -> Served {
    let trust_home = TempDir::new().unwrap();
    let trust = TrustList::at(trust_home.path());
    let clock = Arc::new(TestClock(Mutex::new(
        "2026-11-22T12:00:00Z".parse().unwrap(),
    )));
    let cfg = ServerConfig {
        open: Box::new(|root| Ok(vendored_project(root))),
        cache: test_cache(),
        trust: Some(trust.clone()),
        clock: clock.clone(),
    };
    let (server_end, editor_end) = Connection::memory();
    let server = std::thread::spawn(move || serve(server_end, cfg).unwrap());
    let root = canonical(dir).unwrap();
    let s = Served {
        editor: editor_end,
        root: root.clone(),
        server: Some(server),
        inbox: RefCell::new(VecDeque::new()),
        requests_sent: Cell::new(0),
        clock,
        trust,
        handshake: RefCell::new(Value::Null),
        _trust_home: trust_home,
    };
    let id = s.request(
        "initialize",
        json!({ "capabilities": capabilities, "rootUri": uri_of(&root).as_str(),
                "initializationOptions": options }),
    );
    *s.handshake.borrow_mut() = s.response(id).response_result.unwrap();
    s.notify("initialized", json!({}));
    s
}

impl Served {
    fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    fn uri(&self, relative: &str) -> String {
        uri_of(&self.path(relative)).as_str().to_string()
    }

    fn request(&self, method: &str, params: Value) -> i32 {
        let id = self.requests_sent.get() + 1;
        self.requests_sent.set(id);
        let request = Request::new(RequestId::from(id), method.into(), params);
        self.editor.sender.send(Message::Request(request)).unwrap();
        id
    }

    fn notify(&self, method: &str, params: Value) {
        let note = Notification::new(method.into(), params);
        self.editor
            .sender
            .send(Message::Notification(note))
            .unwrap();
    }

    fn reply(&self, id: RequestId, result: Value) {
        let response = Response {
            id,
            response_result: Ok(result),
        };
        self.editor
            .sender
            .send(Message::Response(response))
            .unwrap();
    }

    /// The editor opens a file from the disk at version 1.
    fn open(&self, relative: &str) {
        let path = self.path(relative);
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        self.notify(
            "textDocument/didOpen",
            json!({ "textDocument": {
                "uri": uri_of(&path).as_str(), "languageId": "", "version": 1, "text": text
            }}),
        );
    }

    /// The editor saves a file that was changed on the disk.
    fn save(&self, relative: &str) {
        self.notify(
            "textDocument/didSave",
            json!({ "textDocument": { "uri": self.uri(relative) } }),
        );
    }

    fn close(&self, relative: &str) {
        self.notify(
            "textDocument/didClose",
            json!({ "textDocument": { "uri": self.uri(relative) } }),
        );
    }

    /// The next message from the server; a document to show is answered as a real editor would.
    fn pull(&self, deadline: Instant) -> Option<Message> {
        let left = deadline.saturating_duration_since(Instant::now());
        let message = self.editor.receiver.recv_timeout(left).ok()?;
        if let Message::Request(r) = &message
            && r.method == "window/showDocument"
        {
            self.reply(r.id.clone(), json!({ "success": true }));
        }
        Some(message)
    }

    fn wait_for(&self, within: Duration, wanted: impl Fn(&Message) -> bool) -> Option<Message> {
        let waiting = self.inbox.borrow().iter().position(&wanted);
        if let Some(i) = waiting {
            return self.inbox.borrow_mut().remove(i);
        }
        let deadline = Instant::now() + within;
        while let Some(message) = self.pull(deadline) {
            if wanted(&message) {
                return Some(message);
            }
            self.inbox.borrow_mut().push_back(message);
        }
        None
    }

    fn all_within(&self, within: Duration) -> Vec<Message> {
        let deadline = Instant::now() + within;
        while let Some(message) = self.pull(deadline) {
            self.inbox.borrow_mut().push_back(message);
        }
        self.inbox.borrow_mut().drain(..).collect()
    }

    /// Every message the server sent before it answered a request sent now (the code actions
    /// on the first line of a file). The server handles what the editor sends in order, so
    /// everything an earlier save made it send has arrived by then, however busy the machine.
    ///
    /// Example: after `s.save(WORKOUT_PATH)`, `s.all_before_an_answer(WORKOUT_PATH)` holds every
    /// edit and message the save made the server send, and nothing is left to arrive later.
    fn all_before_an_answer(&self, relative: &str) -> Vec<Message> {
        let id = self.request(
            "textDocument/codeAction",
            json!({
                "textDocument": { "uri": self.uri(relative) },
                "range": { "start": { "line": 0, "character": 0 },
                           "end": { "line": 0, "character": 0 } },
                "context": { "diagnostics": [] },
            }),
        );
        self.response(id);
        self.inbox.borrow_mut().drain(..).collect()
    }

    fn response(&self, id: i32) -> Response {
        let id = RequestId::from(id);
        match self.wait_for(WAIT, |m| matches!(m, Message::Response(r) if r.id == id)) {
            Some(Message::Response(r)) => r,
            _ => panic!("no response to request {id}"),
        }
    }

    /// Runs a command and returns its reply.
    fn command(&self, command: &str, arguments: Value) -> Value {
        let id = self.request(
            "workspace/executeCommand",
            json!({ "command": command, "arguments": arguments }),
        );
        self.response(id).response_result.expect("a reply")
    }

    /// The error a command is refused with.
    fn command_error(&self, command: &str) -> String {
        let id = self.request(
            "workspace/executeCommand",
            json!({ "command": command, "arguments": [] }),
        );
        self.response(id)
            .response_result
            .expect_err("an error")
            .message
    }

    /// The next diagnostics published for a file.
    fn marks(&self, relative: &str) -> Vec<Diagnostic> {
        let uri = self.uri(relative);
        let message = self
            .wait_for(WAIT, |m| is_publish_for(m, &uri))
            .unwrap_or_else(|| panic!("no diagnostics for {relative}"));
        let Message::Notification(note) = message else {
            unreachable!()
        };
        serde_json::from_value(note.params["diagnostics"].clone()).unwrap()
    }

    /// The next document the server asked the editor to show.
    fn shown_document(&self) -> Value {
        let message = self
            .wait_for(
                WAIT,
                |m| matches!(m, Message::Request(r) if r.method == "window/showDocument"),
            )
            .expect("a document shown");
        let Message::Request(request) = message else {
            unreachable!()
        };
        request.params
    }

    fn stop(mut self) {
        let id = self.request("shutdown", Value::Null);
        self.response(id);
        self.notify("exit", Value::Null);
        self.server.take().unwrap().join().unwrap();
    }
}

fn is_publish_for(message: &Message, uri: &str) -> bool {
    matches!(message, Message::Notification(n)
        if n.method == "textDocument/publishDiagnostics" && n.params["uri"] == uri)
}

// ---- Task B1: the skeleton ----

const COMMANDS: [&str; 16] = [
    "spellbook.generators",
    "spellbook.choices",
    "spellbook.form",
    "spellbook.formEdit",
    "spellbook.plan",
    "spellbook.apply",
    "spellbook.model",
    "spellbook.open",
    "spellbook.steps",
    "spellbook.check",
    "spellbook.status",
    "spellbook.next",
    "spellbook.test",
    "spellbook.testStop",
    "spellbook.testResults",
    "spellbook.testsFor",
];

#[test]
fn the_handshake_announces_the_commands_code_actions_and_full_text_sync() {
    let dir = bistro_project();
    let s = served(dir.path());
    let caps = s.handshake.borrow()["capabilities"].clone();
    let mut commands: Vec<String> =
        serde_json::from_value(caps["executeCommandProvider"]["commands"].clone()).unwrap();
    commands.sort();
    let mut wanted: Vec<String> = COMMANDS.map(String::from).to_vec();
    wanted.sort();
    assert_eq!(commands, wanted);
    // the whole text of each change, so an open region file's version and text are known
    assert_eq!(caps["textDocumentSync"]["change"], json!(1));
    assert_eq!(caps["textDocumentSync"]["openClose"], json!(true));
    assert_eq!(caps["codeActionProvider"], json!(true));
    assert_eq!(caps["codeLensProvider"]["resolveProvider"], json!(false));
    s.stop();
}

#[test]
fn an_unknown_command_is_refused_by_name() {
    let dir = bistro_project();
    let s = served(dir.path());
    assert!(
        s.command_error("spellbook.nothing")
            .contains("spellbook.nothing")
    );
    s.stop();
}

// ---- Task B2: generators, choices, plan ----

const MAIN: &str = "src/bistro/booking/commands/cancel_table.py";
const RUNNER: &str = "[model.providers.mine]\nrunner = \"/x/run\"\n";

#[test]
fn generators_lists_the_command_generator_with_its_inputs() {
    let dir = bistro_project();
    write_file(
        dir.path(),
        ".sorcerer/spellbook/generators/broken/generator.toml",
        "nonsense = [",
    );
    let s = served(dir.path());
    let reply = s.command("spellbook.generators", json!([]));
    let generators = reply.as_array().unwrap();
    // the broken one is left out
    assert_eq!(generators.len(), 1, "{reply}");
    assert_eq!(generators[0]["id"], "command");
    assert_eq!(generators[0]["name"], "Command");
    let inputs: Vec<(&str, &str)> = generators[0]["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| (i["name"].as_str().unwrap(), i["type"].as_str().unwrap()))
        .collect();
    assert_eq!(
        inputs,
        [("app", "enum"), ("service", "enum"), ("command", "ident")]
    );
    assert_eq!(generators[0]["inputs"][0]["optional"], false);
    s.stop();
}

#[test]
fn the_generators_list_says_list() {
    let dir = bistro_with_listing();
    let s = served(dir.path());
    let reply = s.command("spellbook.generators", json!([]));
    let listing = reply
        .as_array()
        .unwrap()
        .iter()
        .find(|generator| generator["id"] == "listing")
        .unwrap();
    assert_eq!(listing["inputs"][1]["name"], "fields");
    assert_eq!(listing["inputs"][1]["type"], "list");
    let stop = s.command(
        "spellbook.plan",
        json!(["listing", { "model": "dish", "fields": "weight:flaot" }]),
    );
    assert_eq!(stop["input"], "fields", "{stop}");
    s.stop();
}

#[test]
fn the_generators_list_carries_an_inputs_default_for_the_editors_box() {
    let dir = bistro_project();
    support::write_generator(
        dir.path(),
        "paged",
        "name = \"Paged\"\nsummary = \"A list\"\nlanguage = \"python\"\n\n[inputs.page_size]\ntype = \"text\"\nprompt = \"How many rows a page shows\"\ndefault = \"50\"\n\n[inputs.title]\ntype = \"text\"\nprompt = \"The title\"\n\n[[edits]]\ncreate = \"src/bistro/paged.py\"\ntemplate = \"paged.py.dt\"\n",
        &[("paged.py.dt", "x = 1\n")],
    );
    let s = served(dir.path());
    let reply = s.command("spellbook.generators", json!([]));
    let paged = reply
        .as_array()
        .unwrap()
        .iter()
        .find(|generator| generator["id"] == "paged")
        .unwrap();
    assert_eq!(paged["inputs"][0]["default"], "50");
    assert!(paged["inputs"][1].get("default").is_none(), "{paged}");
    s.stop();
}

#[test]
fn the_generators_list_says_which_enum_takes_new_names() {
    let dir = support::bistro_with_shape();
    let s = served(dir.path());
    let reply = s.command("spellbook.generators", json!([]));
    let shape = reply
        .as_array()
        .unwrap()
        .iter()
        .find(|generator| generator["id"] == "shape")
        .unwrap();
    assert_eq!(shape["inputs"][0]["allow_new"], true, "{shape}");
    assert!(shape["inputs"][3].get("allow_new").is_none(), "{shape}");
    s.stop();
}

#[test]
fn choices_for_service_after_app() {
    let dir = bistro_project();
    let s = served(dir.path());
    let reply = s.command(
        "spellbook.choices",
        json!(["command", { "app": "bistro" }, "service"]),
    );
    assert_eq!(reply, json!({ "choices": ["booking"] }));
    let reply = s.command("spellbook.choices", json!(["command", {}, "app"]));
    assert_eq!(reply, json!({ "choices": ["bistro"] }));
    // an empty table crosses as an empty list from Lua
    let reply = s.command("spellbook.choices", json!(["command", [], "app"]));
    assert_eq!(reply, json!({ "choices": ["bistro"] }));
    s.stop();
}

#[test]
fn choices_for_an_unknown_generator_is_a_stop() {
    let dir = bistro_project();
    let s = served(dir.path());
    let reply = s.command("spellbook.choices", json!(["nope", {}, "app"]));
    assert!(
        reply["stop"]
            .as_str()
            .unwrap()
            .contains("no generator named nope")
    );
    s.stop();
}

fn given_all() -> Value {
    json!({ "app": "bistro", "service": "booking", "command": "cancel_table" })
}

#[test]
fn plan_returns_files_and_holes_and_writes_nothing() {
    let dir = bistro_project();
    let s = served(dir.path());
    let reply = s.command("spellbook.plan", json!(["command", given_all()]));
    assert!(reply["id"].as_str().unwrap().len() == 8, "{reply}");
    let files = reply["files"].as_array().unwrap();
    let statuses: Vec<(&str, &str)> = files
        .iter()
        .map(|f| (f["path"].as_str().unwrap(), f["status"].as_str().unwrap()))
        .collect();
    assert_eq!(statuses[0].1, "skipped");
    assert_eq!(statuses[1], (MAIN, "new"));
    assert!(
        files[1]["text"]
            .as_str()
            .unwrap()
            .contains("NotImplementedError")
    );
    assert!(files[1]["lines"].as_u64().unwrap() > 5);
    let holes = reply["holes"].as_array().unwrap();
    let handle = holes.iter().find(|h| h["name"] == "handle").unwrap();
    assert_eq!(handle["kind"], "block");
    assert_eq!(handle["source"], "placeholder");
    assert_eq!(handle["places"][0]["file"], MAIN);
    assert!(handle["places"][0]["line"].as_u64().unwrap() > 0);
    assert!(!dir.path().join(MAIN).exists());
    s.stop();
}

#[test]
fn plan_with_a_missing_input_returns_the_stop_and_choices() {
    let dir = bistro_project();
    write_file(dir.path(), "src/bistro/kitchen/models/__init__.py", "");
    let s = served(dir.path());
    let reply = s.command(
        "spellbook.plan",
        json!(["command", { "app": "bistro", "command": "cancel_table" }]),
    );
    assert!(
        reply["stop"].as_str().unwrap().contains("service"),
        "{reply}"
    );
    assert_eq!(reply["input"], "service");
    assert_eq!(reply["choices"], json!(["booking", "kitchen"]));
    s.stop();
}

#[test]
fn an_untrusted_project_is_refused() {
    let dir = bistro_project();
    write_file(dir.path(), ".sorcerer/config.toml", RUNNER);
    let s = served(dir.path());
    let sentence = "spellbook: this project is not trusted; run \"spellbook trust\" in it";
    for (command, arguments) in [
        ("spellbook.generators", json!([])),
        ("spellbook.choices", json!(["command", {}, "app"])),
        ("spellbook.plan", json!(["command", given_all()])),
        ("spellbook.apply", json!(["abcd1234"])),
    ] {
        assert_eq!(s.command(command, arguments), json!({ "stop": sentence }));
    }
    spellbook::adapters::sequence_dir::trust_checks(&s.trust, &vendored_project(&s.root)).unwrap();
    assert!(s.command("spellbook.generators", json!([])).is_array());
    s.stop();
}

// ---- Task B3: apply and the hole marks ----

const TEST_FILE: &str = "src/bistro/booking/commands/cancel_table__test.py";
const GONE: &str = "that plan is gone (plans last ten minutes); make it again";

fn planned(s: &Served) -> String {
    let plan = s.command("spellbook.plan", json!(["command", given_all()]));
    plan["id"].as_str().unwrap().to_string()
}

fn message_of(mark: &Diagnostic, name: &str) -> bool {
    mark.message.starts_with(&format!("{name} ("))
}

/// The text a range covers on one line of the file.
fn slice_of(text: &str, range: &lsp_types::Range) -> String {
    let row = text.lines().nth(range.start.line as usize).unwrap();
    let units: Vec<u16> = row.encode_utf16().collect();
    String::from_utf16(&units[range.start.character as usize..range.end.character as usize])
        .unwrap()
}

#[test]
fn apply_reply_lists_the_stops_in_order() {
    let dir = bistro_project();
    let s = served(dir.path());
    let id = planned(&s);
    let reply = s.command("spellbook.apply", json!([id]));
    let stops = reply["stops"].as_array().unwrap();
    let named: Vec<(&str, &str)> = stops
        .iter()
        .map(|stop| {
            (
                stop["file"].as_str().unwrap(),
                stop["name"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        named,
        [
            (MAIN, "field"),
            (MAIN, "type"),
            (MAIN, "handle"),
            (TEST_FILE, "field")
        ]
    );
    for stop in stops {
        let range: lsp_types::Range = serde_json::from_value(stop["range"].clone()).unwrap();
        let text =
            std::fs::read_to_string(dir.path().join(stop["file"].as_str().unwrap())).unwrap();
        assert!(!slice_of(&text, &range).is_empty(), "{stop}");
        assert!(stop["kind"].is_string() && stop["instruction"].is_string());
    }
    let main_text = std::fs::read_to_string(dir.path().join(MAIN)).unwrap();
    let first: lsp_types::Range = serde_json::from_value(stops[0]["range"].clone()).unwrap();
    assert_eq!(slice_of(&main_text, &first), "todo_field");
    assert_eq!(reply["first"]["file"], MAIN);
    assert_eq!(reply["first"]["line"], first.start.line + 1);
    let shown = s.shown_document();
    assert_eq!(shown["selection"], stops[0]["range"]);
    s.stop();
}

#[test]
fn apply_asked_not_to_open_the_first_hole_shows_no_document() {
    let dir = bistro_project();
    let s = served(dir.path());
    let id = planned(&s);
    let reply = s.command("spellbook.apply", json!([id, { "open_first_hole": false }]));
    assert_eq!(reply["first"]["file"], MAIN, "{reply}");
    let shown = s
        .all_within(Duration::ZERO)
        .iter()
        .any(|m| matches!(m, Message::Request(r) if r.method == "window/showDocument"));
    assert!(!shown, "a document was shown");
    s.stop();
}

#[test]
fn apply_writes_publishes_marks_and_shows_the_first_hole() {
    let dir = bistro_project();
    let s = served(dir.path());
    let id = planned(&s);
    let reply = s.command("spellbook.apply", json!([id]));
    assert_eq!(reply["written"], json!([MAIN, TEST_FILE]));
    assert_eq!(
        reply["skipped"],
        json!(["src/bistro/booking/commands/__init__.py"])
    );
    assert!(reply["refused"].is_null(), "{reply}");
    assert!(dir.path().join(MAIN).exists());
    assert!(dir.path().join(TEST_FILE).exists());
    assert_eq!(reply["holes"].as_array().unwrap().len(), 6);
    let first_line = reply["first"]["line"].as_u64().unwrap();
    assert_eq!(reply["first"]["file"], MAIN);

    let shown = s.shown_document();
    assert_eq!(shown["uri"], s.uri(MAIN));
    assert_eq!(shown["selection"]["start"]["line"], first_line - 1);

    let marks = s.marks(MAIN);
    let names: Vec<&str> = marks
        .iter()
        .map(|m| m.message.split(' ').next().unwrap())
        .collect();
    assert_eq!(names, ["field", "type", "handle"]);
    let handle = marks.iter().find(|m| message_of(m, "handle")).unwrap();
    assert_eq!(
        handle.message,
        "handle (block): its first case, from the test file beside it"
    );
    assert_eq!(handle.source.as_deref(), Some("spellbook"));
    assert_eq!(
        handle.code,
        Some(lsp_types::NumberOrString::String("hole".into()))
    );
    assert_eq!(
        handle.severity,
        Some(lsp_types::DiagnosticSeverity::INFORMATION)
    );
    let on_disk = std::fs::read_to_string(dir.path().join(MAIN)).unwrap();
    assert!(
        slice_of(&on_disk, &handle.range).starts_with("raise NotImplementedError(\"hole handle:"),
        "{on_disk}"
    );
    let field = marks.iter().find(|m| message_of(m, "field")).unwrap();
    assert_eq!(slice_of(&on_disk, &field.range), "todo_field");
    let test_marks = s.marks(TEST_FILE);
    assert_eq!(test_marks.len(), 1);
    assert!(message_of(&test_marks[0], "field"));
    s.stop();
}

#[test]
fn apply_of_an_unknown_plan_says_it_is_gone() {
    let dir = bistro_project();
    let s = served(dir.path());
    assert_eq!(
        s.command("spellbook.apply", json!(["deadbeef"])),
        json!({ "stop": GONE })
    );
    s.stop();
}

#[test]
fn a_plan_is_applied_once() {
    let dir = bistro_project();
    let s = served(dir.path());
    let id = planned(&s);
    assert!(s.command("spellbook.apply", json!([id]))["written"].is_array());
    assert_eq!(
        s.command("spellbook.apply", json!([id])),
        json!({ "stop": GONE })
    );
    s.stop();
}

#[test]
fn a_plan_expires_after_ten_minutes() {
    let dir = bistro_project();
    let s = served(dir.path());
    let id = planned(&s);
    *s.clock.0.lock().unwrap() = "2026-11-22T12:11:00Z".parse().unwrap();
    assert_eq!(
        s.command("spellbook.apply", json!([id])),
        json!({ "stop": GONE })
    );
    assert!(!dir.path().join(MAIN).exists());
    s.stop();
}

#[test]
fn a_file_that_appeared_after_the_plan_is_reported_refused() {
    let dir = bistro_project();
    let s = served(dir.path());
    let id = planned(&s);
    write_file(dir.path(), MAIN, "# mine\n");
    let reply = s.command("spellbook.apply", json!([id]));
    assert_eq!(reply["refused"]["path"], MAIN);
    assert!(reply["refused"]["why"].is_string());
    assert_eq!(reply["written"], json!([]));
    assert!(reply["first"].is_null());
    s.stop();
}

// ---- Task B4: marks follow the disk on open and save ----

/// Applies the plan and takes the marks the apply published, so the next ones are the test's.
fn applied(s: &Served) {
    let id = planned(s);
    s.command("spellbook.apply", json!([id]));
    s.marks(MAIN);
    s.marks(TEST_FILE);
}

fn fill_handle_on_disk(dir: &Path) {
    let path = dir.join(MAIN);
    let text = std::fs::read_to_string(&path).unwrap();
    let filled: Vec<String> = text
        .lines()
        .map(|line| {
            if line.contains("hole handle") {
                "        return Ok(None)".to_string()
            } else {
                line.to_string()
            }
        })
        .collect();
    std::fs::write(path, filled.join("\n") + "\n").unwrap();
}

#[test]
fn opening_a_generated_file_shows_its_marks() {
    let dir = bistro_project();
    let s = served(dir.path());
    applied(&s);
    s.open(MAIN);
    assert_eq!(s.marks(MAIN).len(), 3);
    s.stop();
}

#[test]
fn saving_a_file_whose_placeholder_was_replaced_drops_its_mark() {
    let dir = bistro_project();
    let s = served(dir.path());
    applied(&s);
    s.open(MAIN);
    s.marks(MAIN);
    fill_handle_on_disk(dir.path());
    s.save(MAIN);
    let marks = s.marks(MAIN);
    let names: Vec<&str> = marks
        .iter()
        .map(|m| m.message.split(' ').next().unwrap())
        .collect();
    assert_eq!(names, ["field", "type"]);
    s.stop();
}

#[test]
fn closing_clears_the_marks() {
    let dir = bistro_project();
    let s = served(dir.path());
    applied(&s);
    s.open(MAIN);
    s.marks(MAIN);
    s.close(MAIN);
    assert!(s.marks(MAIN).is_empty());
    s.stop();
}

#[test]
fn a_file_outside_the_project_gets_nothing() {
    let dir = bistro_project();
    let elsewhere = tempfile::tempdir().unwrap();
    std::fs::write(elsewhere.path().join("x.py"), "x = 1\n").unwrap();
    let s = served(dir.path());
    s.notify(
        "textDocument/didOpen",
        json!({ "textDocument": {
            "uri": uri_of(&canonical(&elsewhere.path().join("x.py")).unwrap()).as_str(),
            "languageId": "", "version": 1, "text": "x = 1\n" }}),
    );
    let seen = s.all_within(QUIET);
    assert!(
        !seen.iter().any(|m| matches!(m, Message::Notification(n)
            if n.method == "textDocument/publishDiagnostics")),
        "{seen:?}"
    );
    s.stop();
}

#[test]
fn an_untrusted_project_publishes_no_marks() {
    let dir = bistro_project();
    let s = served(dir.path());
    applied(&s);
    write_file(dir.path(), ".sorcerer/config.toml", RUNNER);
    s.open(MAIN);
    let seen = s.all_within(QUIET);
    assert!(
        !seen.iter().any(|m| matches!(m, Message::Notification(n)
            if n.method == "textDocument/publishDiagnostics")),
        "{seen:?}"
    );
    s.stop();
}

#[test]
fn an_untrusted_project_says_so_once_on_open_and_save() {
    let dir = bistro_project();
    write_file(dir.path(), ".sorcerer/config.toml", RUNNER);
    let s = served(dir.path());
    s.open(MAIN);
    s.save(MAIN);
    let said: Vec<String> = s
        .all_within(QUIET)
        .into_iter()
        .filter_map(|m| match m {
            Message::Notification(n) if n.method == "window/showMessage" => {
                n.params["message"].as_str().map(String::from)
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        said,
        ["spellbook: this project is not trusted; run \"spellbook trust\" in it"]
    );
    s.stop();
}

#[test]
fn spellbook_off_in_the_config_refuses_commands_and_shows_no_marks() {
    let dir = bistro_project();
    write_file(
        dir.path(),
        ".sorcerer/config.toml",
        "[spellbook]\nenabled = false\n",
    );
    let s = served(dir.path());
    let sentence = "spellbook is off in this project ([spellbook] enabled = false)";
    assert_eq!(
        s.command("spellbook.generators", json!([])),
        json!({ "stop": sentence })
    );
    s.open(MAIN);
    let seen = s.all_within(QUIET);
    assert!(
        !seen.iter().any(|m| matches!(m, Message::Notification(n)
            if n.method == "textDocument/publishDiagnostics")),
        "{seen:?}"
    );
    s.stop();
}

// ---- Task C8: findings ----

const CLOSE: &str = "src/bistro/booking/commands/close_table.py";

fn code_of(mark: &Diagnostic) -> String {
    match mark.code.as_ref() {
        Some(lsp_types::NumberOrString::String(code)) => code.clone(),
        other => format!("{other:?}"),
    }
}

#[test]
fn saving_a_command_with_sqlite3_shows_an_error() {
    let dir = bistro_project();
    use_corpus_rules(dir.path(), "bistro");
    write_file(dir.path(), CLOSE, "from dataclasses import dataclass\n");
    let s = served(dir.path());
    s.open(CLOSE);
    assert!(s.marks(CLOSE).is_empty());
    write_file(
        dir.path(),
        CLOSE,
        "from dataclasses import dataclass\nimport sqlite3\n",
    );
    s.save(CLOSE);
    let marks = s.marks(CLOSE);
    assert_eq!(marks.len(), 1);
    let finding = &marks[0];
    assert_eq!(finding.severity, Some(lsp_types::DiagnosticSeverity::ERROR));
    assert_eq!(code_of(finding), "commands-use-ports");
    assert_eq!(finding.source.as_deref(), Some("spellbook"));
    assert_eq!(finding.range.start.line, 1);
    assert!(
        finding
            .message
            .starts_with("Commands and queries talk to ports")
    );
    // an allow with a reason clears it
    write_file(
        dir.path(),
        CLOSE,
        "import sqlite3  # spellbook:allow commands-use-ports — migration\n",
    );
    s.save(CLOSE);
    assert!(s.marks(CLOSE).is_empty());
    s.stop();
}

#[test]
fn a_baselined_finding_is_a_hint_marked_existing() {
    let dir = bistro_project();
    use_corpus_rules(dir.path(), "bistro");
    write_file(
        dir.path(),
        CLOSE,
        "from dataclasses import dataclass\nimport sqlite3\n",
    );
    let wired = support::wired_at(dir.path());
    let checking = wired.checking().unwrap();
    let found = spellbook::usecases::check_project::check_project(&checking.deps()).unwrap();
    spellbook::adapters::baseline_toml::write_baseline(
        &wired.project,
        &spellbook::domain::baseline::Baseline::of(&found),
    )
    .unwrap();
    let s = served(dir.path());
    s.open(CLOSE);
    let marks = s.marks(CLOSE);
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].severity, Some(lsp_types::DiagnosticSeverity::HINT));
    assert!(
        marks[0].message.ends_with(" (existing)"),
        "{}",
        marks[0].message
    );
    s.stop();
}

#[test]
fn marks_and_findings_are_published_together() {
    let dir = bistro_project();
    use_corpus_rules(dir.path(), "bistro");
    let s = served(dir.path());
    applied(&s);
    let text = std::fs::read_to_string(dir.path().join(MAIN)).unwrap();
    std::fs::write(
        dir.path().join(MAIN),
        text.replacen(
            "from dataclasses import dataclass\n",
            "from dataclasses import dataclass\nimport sqlite3\n",
            1,
        ),
    )
    .unwrap();
    s.open(MAIN);
    let marks = s.marks(MAIN);
    let codes: Vec<String> = marks.iter().map(code_of).collect();
    assert_eq!(
        codes.iter().filter(|c| *c == "hole").count(),
        3,
        "{codes:?}"
    );
    assert_eq!(
        codes.iter().filter(|c| *c == "commands-use-ports").count(),
        1,
        "{codes:?}"
    );
    // the finding is not what the first hole is
    s.stop();
}

#[test]
fn a_broken_rules_file_is_said_once_and_findings_are_left_out() {
    let dir = bistro_project();
    write_file(
        dir.path(),
        ".sorcerer/spellbook/rules.toml",
        "[rules.a]\nfiles = \"x\"\n",
    );
    write_file(dir.path(), CLOSE, "import sqlite3\n");
    let s = served(dir.path());
    s.open(CLOSE);
    assert!(s.marks(CLOSE).is_empty());
    s.save(CLOSE);
    s.marks(CLOSE);
    let said: Vec<Message> = s
        .all_within(QUIET)
        .into_iter()
        .filter(|m| matches!(m, Message::Notification(n) if n.method == "window/showMessage"))
        .collect();
    assert_eq!(said.len(), 1, "{said:?}");
    let Message::Notification(note) = &said[0] else {
        unreachable!()
    };
    assert!(
        note.params["message"]
            .as_str()
            .unwrap()
            .contains("rule a: `message` is missing"),
        "{note:?}"
    );
    s.stop();
}

// ---- M2a Part B1: a finding's fixes as code actions ----

/// The code actions the server offers on one line (from 0) of a file.
/// The code actions on a row, the test actions every paired file offers left out (bistro's
/// Python files pair with their tests).
fn code_actions(s: &Served, relative: &str, row: u32) -> Vec<Value> {
    every_code_action(s, relative, row)
        .into_iter()
        .filter(|action| !is_test_action(action))
        .collect()
}

fn is_test_action(action: &Value) -> bool {
    let title = action["title"].as_str().unwrap_or_default();
    title.starts_with("spellbook: Test ") || title.starts_with("spellbook: Go to ")
}

/// Every code action on a row, asked as the editor does on its own (a cursor move).
fn automatic_code_actions(s: &Served, relative: &str, row: u32) -> Vec<Value> {
    asked_code_actions(
        s,
        relative,
        row,
        json!({ "diagnostics": [], "triggerKind": 2 }),
    )
}

/// Every code action on a row.
fn every_code_action(s: &Served, relative: &str, row: u32) -> Vec<Value> {
    asked_code_actions(s, relative, row, json!({ "diagnostics": [] }))
}

fn asked_code_actions(s: &Served, relative: &str, row: u32, context: Value) -> Vec<Value> {
    let id = s.request(
        "textDocument/codeAction",
        json!({
            "textDocument": { "uri": s.uri(relative) },
            "range": { "start": { "line": row, "character": 0 },
                       "end": { "line": row, "character": 0 } },
            "context": context,
        }),
    );
    let reply = s.response(id).response_result.expect("a reply");
    serde_json::from_value(reply).unwrap_or_default()
}

/// The fix fixture served, the command file opened and its findings published.
fn served_with_the_finding(dir: &Path) -> Served {
    let s = served(dir);
    s.open(CLOSE_TABLE_PATH);
    s.marks(CLOSE_TABLE_PATH);
    s
}

#[test]
fn a_finding_offers_its_fixes_as_quick_fixes_the_first_preferred() {
    let dir = bistro_with_the_fix();
    let s = served_with_the_finding(dir.path());
    let actions = code_actions(&s, CLOSE_TABLE_PATH, 3);
    let titles: Vec<&str> = actions
        .iter()
        .map(|action| action["title"].as_str().unwrap())
        .collect();
    assert_eq!(
        titles,
        [
            "spellbook: Use a port the service has",
            "spellbook: Add a port and use it"
        ]
    );
    let first = &actions[0];
    assert_eq!(first["kind"], "quickfix");
    assert_eq!(first["isPreferred"], true);
    assert_ne!(actions[1]["isPreferred"], true);
    assert_eq!(first["diagnostics"][0]["code"], "commands-use-ports");
    assert_eq!(first["diagnostics"][0]["range"]["start"]["line"], 3);
    assert_eq!(first["command"]["command"], "spellbook.fix");
    assert_eq!(
        first["command"]["arguments"],
        json!([{
            "generator": "use-port",
            "inputs": { "app": "bistro", "service": "booking", "kind": "commands",
                        "unit": "close_table" },
            "missing": ["port"],
            "fix": { "file": CLOSE_TABLE_PATH, "line": 4, "rule": "commands-use-ports",
                     "index": 1, "label": "Use a port the service has", "version": null },
        }])
    );
    assert_eq!(actions[1]["command"]["arguments"][0]["fix"]["index"], 2);
    s.stop();
}

#[test]
fn a_line_without_a_finding_has_no_actions() {
    let dir = bistro_with_the_fix();
    let s = served_with_the_finding(dir.path());
    assert!(code_actions(&s, CLOSE_TABLE_PATH, 0).is_empty());
    s.stop();
}

#[test]
fn only_other_kinds_asked_for_gets_no_quick_fixes() {
    let dir = bistro_with_the_fix();
    let s = served_with_the_finding(dir.path());
    let id = s.request(
        "textDocument/codeAction",
        json!({
            "textDocument": { "uri": s.uri(CLOSE_TABLE_PATH) },
            "range": { "start": { "line": 3, "character": 0 },
                       "end": { "line": 3, "character": 0 } },
            "context": { "diagnostics": [], "only": ["refactor"] },
        }),
    );
    assert_eq!(s.response(id).response_result.unwrap(), json!([]));
    s.stop();
}

#[test]
fn an_untrusted_project_offers_no_fixes() {
    let dir = bistro_with_the_fix();
    write_file(dir.path(), ".sorcerer/config.toml", RUNNER);
    let s = served(dir.path());
    s.open(CLOSE_TABLE_PATH);
    assert!(code_actions(&s, CLOSE_TABLE_PATH, 3).is_empty());
    s.stop();
}

// ---- M2a Part B2: a fix planned ----

/// The use-port fix of the finding on `close_table.py:4`, as the editor sends it to `plan`.
fn use_port_fix(version: Value) -> Value {
    json!({ "file": CLOSE_TABLE_PATH, "line": 4, "rule": "commands-use-ports", "index": 1,
            "version": version })
}

fn use_port_inputs() -> Value {
    json!({ "app": "bistro", "service": "booking", "kind": "commands", "unit": "close_table",
            "port": "table_repository" })
}

fn plan_use_port(s: &Served, version: Value) -> Value {
    s.command(
        "spellbook.plan",
        json!(["use-port", use_port_inputs(), use_port_fix(version)]),
    )
}

#[test]
fn plan_with_a_fix_shows_the_changed_files_and_writes_nothing() {
    let dir = bistro_with_the_fix();
    let before = std::fs::read_to_string(dir.path().join(CLOSE_TABLE_PATH)).unwrap();
    let s = served(dir.path());
    let reply = plan_use_port(&s, json!(1));
    let files = reply["files"]
        .as_array()
        .unwrap_or_else(|| panic!("{reply}"));
    let rows: Vec<(&str, &str)> = files
        .iter()
        .map(|f| (f["path"].as_str().unwrap(), f["status"].as_str().unwrap()))
        .collect();
    assert_eq!(
        rows,
        [
            (CLOSE_TABLE_PATH, "changed"),
            (CLOSE_TABLE_TEST_PATH, "changed")
        ]
    );
    let module = &files[0];
    assert!(module["added"].as_u64().unwrap() > 0, "{module}");
    assert!(module["removed"].as_u64().unwrap() > 0, "{module}");
    let hunk = &module["hunks"][0];
    assert!(hunk["from"].as_u64().unwrap() >= 1, "{hunk}");
    assert!(hunk["to"].as_u64().unwrap() >= hunk["from"].as_u64().unwrap());
    assert!(
        hunk["lines"]
            .as_array()
            .unwrap()
            .contains(&json!("-import sqlite3")),
        "{hunk}"
    );
    assert_eq!(reply["fix"]["rule"], "commands-use-ports");
    assert_eq!(reply["fix"]["label"], "Use a port the service has");
    assert_eq!(reply["fix"]["file"], CLOSE_TABLE_PATH);
    assert_eq!(reply["fix"]["line"], 4);
    assert_eq!(
        std::fs::read_to_string(dir.path().join(CLOSE_TABLE_PATH)).unwrap(),
        before
    );
    s.stop();
}

#[test]
fn plan_with_a_fix_whose_finding_is_gone_is_a_stop() {
    let dir = bistro_with_the_fix();
    let s = served(dir.path());
    let reply = s.command(
        "spellbook.plan",
        json!(["use-port", use_port_inputs(),
               { "file": CLOSE_TABLE_PATH, "line": 1, "rule": "commands-use-ports",
                 "index": 1 }]),
    );
    assert_eq!(
        reply,
        json!({ "stop": format!(
            "{CLOSE_TABLE_PATH}:1 has no commands-use-ports finding any more; nothing to fix (run `spellbook check`)"
        ) })
    );
    s.stop();
}

#[test]
fn plan_with_a_fix_already_applied_has_nothing_to_do() {
    let dir = bistro_with_the_fix();
    let s = served(dir.path());
    let reply = plan_use_port(&s, Value::Null);
    for file in reply["files"].as_array().unwrap() {
        write_file(
            dir.path(),
            file["path"].as_str().unwrap(),
            file["text"].as_str().unwrap(),
        );
    }
    assert_eq!(
        plan_use_port(&s, Value::Null),
        json!({ "stop": "nothing to do: the fix is already applied" })
    );
    s.stop();
}

#[test]
fn a_malformed_fix_argument_is_refused() {
    let dir = bistro_with_the_fix();
    let s = served(dir.path());
    let id = s.request(
        "workspace/executeCommand",
        json!({ "command": "spellbook.plan",
                "arguments": ["use-port", use_port_inputs(), { "file": CLOSE_TABLE_PATH }] }),
    );
    let error = s.response(id).response_result.expect_err("an error");
    assert!(error.message.contains("fix"), "{}", error.message);
    s.stop();
}

// ---- M2a Part B3: a fix applied ----

const CHANGED_SINCE: &str = "close_table.py changed since the plan; nothing was applied: fix again";
const CANNOT_EDIT: &str =
    "spellbook: your editor cannot apply edits; changed files were written to disk";

/// The add-port fix (four new files, two changed) of the finding on `close_table.py:4`.
fn plan_add_port(s: &Served, version: Value) -> Value {
    let mut inputs = use_port_inputs();
    inputs["port"] = json!("clock");
    s.command(
        "spellbook.plan",
        json!(["add-port", inputs,
               { "file": CLOSE_TABLE_PATH, "line": 4, "rule": "commands-use-ports", "index": 2,
                 "version": version }]),
    )
}

fn paths_with_status(plan: &Value, status: &str) -> Vec<String> {
    plan["files"]
        .as_array()
        .unwrap_or_else(|| panic!("{plan}"))
        .iter()
        .filter(|file| file["status"] == status)
        .map(|file| file["path"].as_str().unwrap().to_string())
        .collect()
}

fn planned_text(plan: &Value, path: &str) -> String {
    let file = plan["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|file| file["path"] == path)
        .unwrap();
    file["text"].as_str().unwrap().to_string()
}

/// Asks for the apply without waiting for its reply.
fn apply_asked(s: &Served, plan: &Value) -> i32 {
    s.request(
        "workspace/executeCommand",
        json!({ "command": "spellbook.apply", "arguments": [plan["id"]] }),
    )
}

/// The edit the server asked the editor to apply, not answered yet.
fn edit_asked(s: &Served) -> Request {
    match s.wait_for(
        WAIT,
        |m| matches!(m, Message::Request(r) if r.method == "workspace/applyEdit"),
    ) {
        Some(Message::Request(request)) => request,
        _ => panic!("no edit asked"),
    }
}

/// The text with a document's text edits made, as an editor makes them (every range is in the
/// text as it was; the test texts are ASCII, so a UTF-16 column is a byte).
fn with_edits_made(text: &str, edits: &[Value]) -> String {
    let offset = |position: &Value| {
        let line = position["line"].as_u64().unwrap() as usize;
        let column = position["character"].as_u64().unwrap() as usize;
        text.split_inclusive('\n')
            .take(line)
            .map(str::len)
            .sum::<usize>()
            + column
    };
    let mut ranged: Vec<(usize, usize, &str)> = edits
        .iter()
        .map(|edit| {
            (
                offset(&edit["range"]["start"]),
                offset(&edit["range"]["end"]),
                edit["newText"].as_str().unwrap(),
            )
        })
        .collect();
    ranged.sort_by_key(|(start, _, _)| std::cmp::Reverse(*start));
    let mut made = text.to_string();
    for (start, end, new_text) in ranged {
        made.replace_range(start..end, new_text);
    }
    made
}

fn findings_of(marks: &[Diagnostic]) -> usize {
    marks
        .iter()
        .filter(|mark| code_of(mark) == "commands-use-ports")
        .count()
}

#[test]
fn a_fix_lands_as_one_edit_and_its_new_files_are_written_after_the_editors_yes() {
    let dir = bistro_with_the_fix();
    let s = served_editing(dir.path());
    s.open(CLOSE_TABLE_PATH);
    let findings_before = findings_of(&s.marks(CLOSE_TABLE_PATH));
    let on_disk = |path: &str| std::fs::read_to_string(dir.path().join(path)).unwrap();
    let module_before = on_disk(CLOSE_TABLE_PATH);
    let plan = plan_add_port(&s, json!(7));
    let new_files = paths_with_status(&plan, "new");
    assert!(!new_files.is_empty(), "{plan}");
    assert_eq!(
        paths_with_status(&plan, "changed"),
        [CLOSE_TABLE_PATH, CLOSE_TABLE_TEST_PATH]
    );
    let id = apply_asked(&s, &plan);
    let asked = edit_asked(&s);
    assert_eq!(asked.params["label"], "spellbook: Add a port and use it");
    let documents = asked.params["edit"]["documentChanges"].as_array().unwrap();
    assert_eq!(
        documents[0]["textDocument"],
        json!({ "uri": s.uri(CLOSE_TABLE_PATH), "version": 7 })
    );
    assert_eq!(
        documents[1]["textDocument"],
        json!({ "uri": s.uri(CLOSE_TABLE_TEST_PATH), "version": null })
    );
    for (document, path) in documents
        .iter()
        .zip([CLOSE_TABLE_PATH, CLOSE_TABLE_TEST_PATH])
    {
        let edits = document["edits"].as_array().unwrap();
        assert_eq!(
            with_edits_made(&on_disk(path), edits),
            planned_text(&plan, path)
        );
    }
    // nothing is written, and apply is not answered, before the editor says yes
    let answered = RequestId::from(id);
    assert!(
        s.wait_for(
            QUIET,
            |m| matches!(m, Message::Response(r) if r.id == answered)
        )
        .is_none()
    );
    for path in &new_files {
        assert!(!dir.path().join(path).exists(), "{path}");
    }
    s.reply(asked.id, json!({ "applied": true }));
    let reply = s.response(id).response_result.unwrap();
    assert_eq!(
        reply["changed"],
        json!([CLOSE_TABLE_PATH, CLOSE_TABLE_TEST_PATH])
    );
    assert_eq!(reply["written"], json!(new_files));
    for path in &new_files {
        assert!(dir.path().join(path).exists(), "{path}");
    }
    // the changed files are the editor's buffers to save; the disk is not touched
    assert_eq!(on_disk(CLOSE_TABLE_PATH), module_before);
    // the finding the fix answered is gone from the marks, read from the planned text
    assert_eq!(findings_of(&s.marks(CLOSE_TABLE_PATH)), findings_before - 1);
    s.stop();
}

#[test]
fn an_edit_the_editor_refuses_writes_nothing_and_says_to_fix_again() {
    let dir = bistro_with_the_fix();
    let s = served_editing(dir.path());
    let plan = plan_add_port(&s, json!(3));
    let id = apply_asked(&s, &plan);
    let asked = edit_asked(&s);
    s.reply(
        asked.id,
        json!({ "applied": false, "failureReason": "version moved" }),
    );
    assert_eq!(
        s.response(id).response_result.unwrap(),
        json!({ "stop": CHANGED_SINCE })
    );
    for path in paths_with_status(&plan, "new") {
        assert!(!dir.path().join(&path).exists(), "{path}");
    }
    assert_eq!(
        s.command("spellbook.apply", json!([plan["id"]])),
        json!({ "stop": GONE })
    );
    s.stop();
}

#[test]
fn an_editor_that_cannot_apply_edits_gets_the_changes_on_disk_said_once() {
    let dir = bistro_with_the_fix();
    let s = served(dir.path());
    let plan = plan_use_port(&s, json!(1));
    let reply = s.command("spellbook.apply", json!([plan["id"]]));
    assert_eq!(
        reply["changed"],
        json!([CLOSE_TABLE_PATH, CLOSE_TABLE_TEST_PATH])
    );
    for path in [CLOSE_TABLE_PATH, CLOSE_TABLE_TEST_PATH] {
        assert_eq!(
            std::fs::read_to_string(dir.path().join(path)).unwrap(),
            planned_text(&plan, path)
        );
    }
    let said: Vec<Message> = s
        .all_within(QUIET)
        .into_iter()
        .filter(|m| {
            matches!(m, Message::Notification(n)
            if n.method == "window/showMessage" && n.params["message"] == CANNOT_EDIT)
        })
        .collect();
    assert_eq!(said.len(), 1, "{said:?}");
    s.stop();
}

#[test]
fn a_file_edited_on_disk_after_the_plan_stops_the_apply() {
    let dir = bistro_with_the_fix();
    let s = served(dir.path());
    let plan = plan_use_port(&s, json!(1));
    let path = dir.path().join(CLOSE_TABLE_PATH);
    let edited = std::fs::read_to_string(&path).unwrap() + "# mine\n";
    std::fs::write(&path, &edited).unwrap();
    assert_eq!(
        s.command("spellbook.apply", json!([plan["id"]])),
        json!({ "stop": CHANGED_SINCE })
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
    s.stop();
}

// ---- M2a Part B4: a hole in a changed file ----

#[test]
fn a_hole_the_fix_leaves_in_a_changed_file_is_marked_and_shown_before_the_save() {
    let dir = bistro_with_the_fix();
    let s = served_editing(dir.path());
    let text = std::fs::read_to_string(dir.path().join(CLOSE_TABLE_PATH)).unwrap();
    let connect_line = text
        .lines()
        .position(|line| line.contains("sqlite3.connect"))
        .unwrap()
        + 1;
    let plan = s.command(
        "spellbook.plan",
        json!(["use-port", use_port_inputs(),
               { "file": CLOSE_TABLE_PATH, "line": connect_line, "rule": "commands-use-ports",
                 "index": 1, "version": 2 }]),
    );
    assert_eq!(plan["holes"].as_array().map(Vec::len), Some(1), "{plan}");
    let id = apply_asked(&s, &plan);
    let asked = edit_asked(&s);
    s.reply(asked.id, json!({ "applied": true }));
    let reply = s.response(id).response_result.unwrap();
    let stops = reply["stops"].as_array().unwrap();
    assert_eq!(stops.len(), 1, "{reply}");
    assert_eq!(stops[0]["file"], CLOSE_TABLE_PATH);
    let range: lsp_types::Range = serde_json::from_value(stops[0]["range"].clone()).unwrap();
    let planned = planned_text(&plan, CLOSE_TABLE_PATH);
    assert!(slice_of(&planned, &range).contains("hole"), "{reply}");
    assert_eq!(s.shown_document()["selection"], stops[0]["range"]);
    let marks = s.marks(CLOSE_TABLE_PATH);
    assert_eq!(
        marks.iter().filter(|mark| code_of(mark) == "hole").count(),
        1
    );
    s.stop();
}

/// bistro with the fix, its test file still holding a hole an older generation left (the
/// `command` generator's `todo_field`), as `holes.json` records it.
fn bistro_with_the_fix_and_an_older_hole() -> TempDir {
    let dir = bistro_with_the_fix();
    let test = CLOSE_TABLE_TEST.replace("table_id=", "todo_field=");
    write_file(dir.path(), CLOSE_TABLE_TEST_PATH, &test);
    let line = test.lines().position(|l| l.contains("todo_field")).unwrap() + 1;
    let older = json!({ "version": 1, "data": { "holes": [{
        "generation": "older", "generator": "command", "file": CLOSE_TABLE_TEST_PATH,
        "line": line, "name": "field", "kind": "ident", "instruction": "its first input",
        "placeholder": "todo_field", "edges": "" }] } });
    write_file(
        dir.path(),
        ".sorcerer/state/spellbook/holes.json",
        &older.to_string(),
    );
    dir
}

#[test]
fn a_fix_with_no_holes_of_its_own_opens_no_hole_and_leaves_the_older_ones_marked() {
    let dir = bistro_with_the_fix_and_an_older_hole();
    let s = served_editing(dir.path());
    let plan = plan_use_port(&s, json!(2));
    assert_eq!(
        paths_with_status(&plan, "changed"),
        [CLOSE_TABLE_PATH, CLOSE_TABLE_TEST_PATH]
    );
    let id = apply_asked(&s, &plan);
    let asked = edit_asked(&s);
    s.reply(asked.id, json!({ "applied": true }));
    let reply = s.response(id).response_result.unwrap();
    // the session walks only the holes this fix wrote: none, so nothing is opened
    assert_eq!(reply["stops"], json!([]), "{reply}");
    assert_eq!(reply["first"], Value::Null, "{reply}");
    // the server asks to show a document before it replies, so it would be here by now
    let before_the_reply = s.all_within(Duration::ZERO);
    let shown = before_the_reply
        .iter()
        .any(|m| matches!(m, Message::Request(r) if r.method == "window/showDocument"));
    assert!(!shown, "a document was shown");
    // the older hole is still a hole, marked in its file
    let test_uri = s.uri(CLOSE_TABLE_TEST_PATH);
    let Some(Message::Notification(published)) = before_the_reply
        .into_iter()
        .rfind(|m| is_publish_for(m, &test_uri))
    else {
        panic!("no marks for {CLOSE_TABLE_TEST_PATH}");
    };
    let marks: Vec<Diagnostic> =
        serde_json::from_value(published.params["diagnostics"].clone()).unwrap();
    assert_eq!(
        marks.iter().filter(|mark| code_of(mark) == "hole").count(),
        1
    );
    s.stop();
}

// ---- the editor opens a changed file while the fix lands ----

/// The marks the server publishes for a file the editor opens now, after what came before is
/// read and dropped.
fn marks_on_open(s: &Served, relative: &str) -> Vec<Diagnostic> {
    s.all_within(QUIET);
    s.open(relative);
    s.marks(relative)
}

#[test]
fn a_changed_file_opened_while_the_fix_lands_is_marked_from_the_plan_not_the_disk() {
    let dir = bistro_with_the_fix();
    let s = served_editing(dir.path());
    let on_disk = findings_of(&marks_on_open(&s, CLOSE_TABLE_PATH));
    let plan = plan_use_port(&s, json!(4));
    let id = apply_asked(&s, &plan);
    let asked = edit_asked(&s);
    // the editor opens the file to land the edit in it, before it answers: the import is gone
    assert_eq!(
        findings_of(&marks_on_open(&s, CLOSE_TABLE_PATH)),
        on_disk - 1
    );
    s.reply(asked.id, json!({ "applied": true }));
    s.response(id);
    // opened again after the edit landed, before the save: the disk still has `import sqlite3`
    assert_eq!(
        findings_of(&marks_on_open(&s, CLOSE_TABLE_PATH)),
        on_disk - 1
    );
    // saved, the disk is the file again (the test's disk is the old text, so the finding is back)
    s.all_within(QUIET);
    s.save(CLOSE_TABLE_PATH);
    assert_eq!(findings_of(&s.marks(CLOSE_TABLE_PATH)), on_disk);
    s.stop();
}

#[test]
fn a_fix_the_editor_refuses_leaves_the_disks_marks() {
    let dir = bistro_with_the_fix();
    let s = served_editing(dir.path());
    let on_disk = findings_of(&marks_on_open(&s, CLOSE_TABLE_PATH));
    let plan = plan_use_port(&s, json!(4));
    let id = apply_asked(&s, &plan);
    let asked = edit_asked(&s);
    assert_eq!(
        findings_of(&marks_on_open(&s, CLOSE_TABLE_PATH)),
        on_disk - 1
    );
    s.reply(asked.id, json!({ "applied": false }));
    s.response(id);
    assert_eq!(findings_of(&s.marks(CLOSE_TABLE_PATH)), on_disk);
    assert_eq!(findings_of(&marks_on_open(&s, CLOSE_TABLE_PATH)), on_disk);
    s.stop();
}

// ---- M2c-2: owned regions in the editor ----

const COMMANDS_MOD: &str = "src/booking/commands/mod.rs";
const CLOSE_TABLE_RS: &str = "src/booking/commands/close_table.rs";
const SYNCED_NOTICE: &str =
    "spellbook: synced region modules in src/booking/commands/mod.rs (+1 \u{2212}0)";

/// A command file written by hand: the region `modules` of `commands/mod.rs` should list it.
fn write_close_table(root: &Path) {
    write_file(
        root,
        CLOSE_TABLE_RS,
        "//! Close a table.\n\npub fn close_table() {}\n",
    );
}

/// The messages the server shows, in order, read until it goes quiet.
fn said_within(s: &Served, within: Duration) -> Vec<String> {
    s.all_within(within)
        .into_iter()
        .filter_map(|m| match m {
            Message::Notification(n) if n.method == "window/showMessage" => {
                n.params["message"].as_str().map(String::from)
            }
            _ => None,
        })
        .collect()
}

/// The next message the server shows.
fn next_said(s: &Served) -> String {
    match s.wait_for(
        WAIT,
        |m| matches!(m, Message::Notification(n) if n.method == "window/showMessage"),
    ) {
        Some(Message::Notification(n)) => n.params["message"].as_str().unwrap().to_string(),
        _ => panic!("nothing said"),
    }
}

fn region_codes(marks: &[Diagnostic]) -> Vec<String> {
    marks
        .iter()
        .map(code_of)
        .filter(|code| code.starts_with("region-"))
        .collect()
}

fn on_disk(root: &Path, path: &str) -> String {
    std::fs::read_to_string(root.join(path)).unwrap()
}

#[test]
fn a_save_syncs_a_region_file_not_open_on_disk_and_says_so() {
    let dir = bistro_rs_with_regions();
    let s = served_editing(dir.path());
    write_close_table(dir.path());
    s.open(CLOSE_TABLE_RS);
    s.save(CLOSE_TABLE_RS);
    assert_eq!(next_said(&s), SYNCED_NOTICE);
    assert!(
        on_disk(dir.path(), COMMANDS_MOD)
            .contains("pub mod close_table;\npub mod create_booking;\n"),
        "{}",
        on_disk(dir.path(), COMMANDS_MOD)
    );
    // a second save has nothing to sync, and says nothing
    s.save(CLOSE_TABLE_RS);
    assert!(said_within(&s, QUIET).is_empty());
    s.stop();
}

#[test]
fn a_save_lands_the_sync_of_an_open_region_file_as_an_edit_the_editor_can_undo() {
    let dir = bistro_rs_with_regions();
    let s = served_editing(dir.path());
    s.open(COMMANDS_MOD);
    assert!(region_codes(&s.marks(COMMANDS_MOD)).is_empty());
    let before = on_disk(dir.path(), COMMANDS_MOD);
    write_close_table(dir.path());
    s.save(CLOSE_TABLE_RS);
    let asked = edit_asked(&s);
    assert_eq!(asked.params["label"], "spellbook: sync region modules");
    let documents = asked.params["edit"]["documentChanges"].as_array().unwrap();
    assert_eq!(documents.len(), 1);
    // tied to the version the editor reported at open
    assert_eq!(
        documents[0]["textDocument"],
        json!({ "uri": s.uri(COMMANDS_MOD), "version": 1 })
    );
    let landed = with_edits_made(&before, documents[0]["edits"].as_array().unwrap());
    assert!(
        landed.contains("pub mod close_table;\npub mod create_booking;\n"),
        "{landed}"
    );
    s.reply(asked.id, json!({ "applied": true }));
    // the editor reports the buffer it changed, as editors do after an edit
    s.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": s.uri(COMMANDS_MOD), "version": 2 },
                "contentChanges": [{ "text": landed }] }),
    );
    assert_eq!(next_said(&s), SYNCED_NOTICE);
    // the buffer is the person's to save: the disk is not touched
    assert_eq!(on_disk(dir.path(), COMMANDS_MOD), before);
    // a save of another file before mod.rs is saved sends no second edit
    s.save(CLOSE_TABLE_RS);
    assert!(
        s.wait_for(
            QUIET,
            |m| matches!(m, Message::Request(r) if r.method == "workspace/applyEdit")
        )
        .is_none()
    );
    s.stop();
}

#[test]
fn a_sync_edit_the_editor_refuses_is_said_and_left_for_the_finding() {
    let dir = bistro_rs_with_regions();
    let s = served_editing(dir.path());
    s.open(COMMANDS_MOD);
    s.marks(COMMANDS_MOD);
    write_close_table(dir.path());
    s.save(CLOSE_TABLE_RS);
    let asked = edit_asked(&s);
    s.reply(
        asked.id,
        json!({ "applied": false, "failureReason": "the buffer moved on" }),
    );
    assert_eq!(
        next_said(&s),
        "spellbook: region modules in src/booking/commands/mod.rs was not synced (the editor refused the edit); run spellbook sync"
    );
    let codes = loop {
        let codes = region_codes(&s.marks(COMMANDS_MOD));
        if !codes.is_empty() {
            break codes;
        }
    };
    assert_eq!(codes, ["region-stale"]);
    s.stop();
}

#[test]
fn sync_on_save_off_shows_the_finding_and_says_so_once() {
    let dir = bistro_rs_with_regions();
    write_file(
        dir.path(),
        ".sorcerer/config.toml",
        "[spellbook]\nsync_on_save = false\n",
    );
    let s = served_editing(dir.path());
    s.open(COMMANDS_MOD);
    s.marks(COMMANDS_MOD);
    let before = on_disk(dir.path(), COMMANDS_MOD);
    write_close_table(dir.path());
    s.save(CLOSE_TABLE_RS);
    let messages = s.all_before_an_answer(CLOSE_TABLE_RS);
    let said: Vec<&str> = messages
        .iter()
        .filter_map(|m| match m {
            Message::Notification(n) if n.method == "window/showMessage" => {
                n.params["message"].as_str()
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        said,
        ["spellbook: 1 region out of date; run spellbook sync"]
    );
    assert!(
        !messages
            .iter()
            .any(|m| matches!(m, Message::Request(r) if r.method == "workspace/applyEdit"))
    );
    let mod_uri = s.uri(COMMANDS_MOD);
    let republished = messages
        .iter()
        .rev()
        .find(|m| is_publish_for(m, &mod_uri))
        .expect("mod.rs republished");
    let Message::Notification(note) = republished else {
        unreachable!()
    };
    let marks: Vec<Diagnostic> =
        serde_json::from_value(note.params["diagnostics"].clone()).unwrap();
    assert_eq!(region_codes(&marks), ["region-stale"]);
    let stale = marks.iter().find(|m| code_of(m) == "region-stale").unwrap();
    assert_eq!(stale.range.start.line, 2);
    assert_eq!(
        stale.message,
        "region modules is out of date (+1 \u{2212}0)"
    );
    assert_eq!(on_disk(dir.path(), COMMANDS_MOD), before);
    // said once for the life of the server
    s.save(CLOSE_TABLE_RS);
    assert!(said_within(&s, QUIET).is_empty());
    s.stop();
}

#[test]
fn a_stale_region_offers_the_sync_as_its_preferred_quick_fix() {
    let dir = bistro_rs_with_regions();
    write_file(
        dir.path(),
        ".sorcerer/config.toml",
        "[spellbook]\nsync_on_save = false\n",
    );
    write_close_table(dir.path());
    let s = served(dir.path());
    s.open(COMMANDS_MOD);
    assert_eq!(region_codes(&s.marks(COMMANDS_MOD)), ["region-stale"]);
    let actions = code_actions(&s, COMMANDS_MOD, 2);
    assert_eq!(actions.len(), 1, "{actions:?}");
    let action = &actions[0];
    assert_eq!(action["title"], "spellbook: Sync region modules");
    assert_eq!(action["isPreferred"], true);
    assert_eq!(action["diagnostics"][0]["code"], "region-stale");
    assert_eq!(
        action["command"]["arguments"],
        json!([{
            "generator": "sync",
            "inputs": { "region": "modules", "file": COMMANDS_MOD },
            "missing": [],
            "fix": { "file": COMMANDS_MOD, "line": 3, "rule": "region-stale", "index": 1,
                     "label": "Sync region modules", "version": null },
        }])
    );
    s.stop();
}

#[test]
fn a_region_not_set_up_offers_to_set_it_up() {
    let dir = bistro_rs_project();
    let s = served(dir.path());
    s.open(COMMANDS_MOD);
    assert_eq!(region_codes(&s.marks(COMMANDS_MOD)), ["region-not-set-up"]);
    let actions = code_actions(&s, COMMANDS_MOD, 0);
    assert_eq!(actions[0]["title"], "spellbook: Set up region modules");
    assert_eq!(
        actions[0]["command"]["arguments"][0]["inputs"],
        json!({ "region": "modules", "file": COMMANDS_MOD, "mode": "init" })
    );
    s.stop();
}

#[test]
fn plan_sync_is_the_refresh_with_region_rows_and_hunks() {
    let dir = bistro_rs_with_regions();
    write_close_table(dir.path());
    let s = served_editing(dir.path());
    // a quick fix sends its finding too; a sync plan does not need it
    let fix = json!({ "file": COMMANDS_MOD, "line": 3, "rule": "region-stale", "index": 1,
                      "version": 4 });
    let plan = s.command(
        "spellbook.plan",
        json!(["sync", { "region": "modules", "file": COMMANDS_MOD }, fix]),
    );
    assert_eq!(plan["generator"], "sync", "{plan}");
    let files = plan["files"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["path"], COMMANDS_MOD);
    assert_eq!(files[0]["status"], "changed");
    assert_eq!(files[0]["region"], "modules");
    assert_eq!(
        (files[0]["added"].clone(), files[0]["removed"].clone()),
        (json!(1), Value::Null)
    );
    let rows = files[0]["hunks"][0]["lines"].as_array().unwrap();
    assert!(rows.contains(&json!("+pub mod close_table;")), "{rows:?}");
    s.stop();
}

const QUERIES_MOD: &str = "src/booking/queries/mod.rs";

#[test]
fn a_syncs_apply_writes_closed_files_to_disk_and_lands_open_ones_tied_to_their_version() {
    let dir = bistro_rs_with_regions();
    write_file(
        dir.path(),
        ".sorcerer/config.toml",
        "[spellbook]\nsync_on_save = false\n",
    );
    write_close_table(dir.path());
    std::fs::remove_file(dir.path().join("src/booking/queries/get_day_schedule.rs")).unwrap();
    let s = served_editing(dir.path());
    s.open(COMMANDS_MOD);
    s.marks(COMMANDS_MOD);
    let commands_before = on_disk(dir.path(), COMMANDS_MOD);
    let plan = s.command("spellbook.plan", json!(["sync", {}]));
    assert_eq!(
        paths_with_status(&plan, "changed"),
        [COMMANDS_MOD, QUERIES_MOD]
    );
    let id = apply_asked(&s, &plan);
    let asked = edit_asked(&s);
    // the closed file is on disk already; the open one only in the edit, with its version
    assert!(!on_disk(dir.path(), QUERIES_MOD).contains("get_day_schedule"));
    let documents = asked.params["edit"]["documentChanges"].as_array().unwrap();
    assert_eq!(
        documents
            .iter()
            .map(|d| d["textDocument"].clone())
            .collect::<Vec<_>>(),
        [json!({ "uri": s.uri(COMMANDS_MOD), "version": 1 })]
    );
    s.reply(asked.id, json!({ "applied": true }));
    let reply = s.response(id).response_result.unwrap();
    assert_eq!(reply["changed"], json!([QUERIES_MOD, COMMANDS_MOD]));
    assert_eq!(reply["stops"], json!([]));
    assert_eq!(on_disk(dir.path(), COMMANDS_MOD), commands_before);
    s.stop();
}

#[test]
fn a_save_syncs_an_open_file_over_its_unsaved_text_tied_to_the_version_last_reported() {
    let dir = bistro_rs_with_regions();
    let s = served_editing(dir.path());
    s.open(COMMANDS_MOD);
    s.marks(COMMANDS_MOD);
    // the person types above the block and does not save
    let typed = format!(
        "// a note, not saved\n{}",
        on_disk(dir.path(), COMMANDS_MOD)
    );
    s.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": s.uri(COMMANDS_MOD), "version": 5 },
                "contentChanges": [{ "text": typed }] }),
    );
    write_close_table(dir.path());
    s.save(CLOSE_TABLE_RS);
    let asked = edit_asked(&s);
    let document = &asked.params["edit"]["documentChanges"][0];
    assert_eq!(
        document["textDocument"],
        json!({ "uri": s.uri(COMMANDS_MOD), "version": 5 })
    );
    let landed = with_edits_made(&typed, document["edits"].as_array().unwrap());
    assert!(landed.starts_with("// a note, not saved\n"), "{landed}");
    assert!(
        landed.contains("pub mod close_table;\npub mod create_booking;\n"),
        "{landed}"
    );
    s.stop();
}

#[test]
fn plan_sync_with_mode_init_sets_the_region_up() {
    let dir = bistro_rs_project();
    let s = served(dir.path());
    let plan = s.command(
        "spellbook.plan",
        json!(["sync", { "region": "ports", "mode": "init", "file": "src/booking/ports/mod.rs" }]),
    );
    let rows: Vec<(Value, Value)> = plan["files"]
        .as_array()
        .unwrap_or_else(|| panic!("{plan}"))
        .iter()
        .map(|file| (file["path"].clone(), file["set_up"].clone()))
        .collect();
    assert_eq!(rows, [(json!("src/booking/ports/mod.rs"), json!(2))]);
    s.stop();
}

#[test]
fn plan_sync_with_nothing_to_do_has_no_files() {
    let dir = bistro_rs_with_regions();
    let s = served(dir.path());
    let plan = s.command("spellbook.plan", json!(["sync", {}]));
    assert_eq!(plan["files"], json!([]), "{plan}");
    s.stop();
}

#[test]
fn plan_sync_in_a_project_with_no_regions_says_there_are_none() {
    let dir = bistro_project();
    let s = served(dir.path());
    let plan = s.command("spellbook.plan", json!(["sync", {}]));
    assert_eq!(
        plan,
        json!({ "stop": "no regions here: declare them in .sorcerer/spellbook/regions.toml" })
    );
    s.stop();
}

#[test]
fn a_generators_plan_names_the_region_it_refreshes() {
    let dir = bistro_rs_with_regions();
    let s = served(dir.path());
    let plan = s.command(
        "spellbook.plan",
        json!(["command", { "service": "booking", "command": "cancel_table" }]),
    );
    let region_rows: Vec<(Value, Value)> = plan["files"]
        .as_array()
        .unwrap_or_else(|| panic!("{plan}"))
        .iter()
        .filter(|file| file["region"].is_string())
        .map(|file| (file["path"].clone(), file["region"].clone()))
        .collect();
    assert_eq!(region_rows, [(json!(COMMANDS_MOD), json!("modules"))]);
    s.stop();
}

// ---- Window slice 1, task 1: an apply lands every changed file where it builds ----

const MAIN_PY: &str = "src/bistro/main.py";

/// A generator that writes a new module and imports it in `main.py`: one new file, one changed.
const TOUCH_TOML: &str = r#"name     = "Touch"
language = "python"

[inputs.thing]
type   = "ident"
prompt = "The thing"

[[edits]]
create = "src/bistro/{= thing|snake =}.py"
text   = "THING = 1\n"

[[edits]]
insert = "src/bistro/main.py"
at     = "end of imports"
text   = "from bistro.{= thing|snake =} import THING"
"#;

fn bistro_with_touch() -> TempDir {
    let dir = bistro_project();
    support::write_generator(dir.path(), "touch", TOUCH_TOML, &[]);
    dir
}

fn plan_touch(s: &Served) -> Value {
    let plan = s.command("spellbook.plan", json!(["touch", { "thing": "lamp" }]));
    assert_eq!(paths_with_status(&plan, "changed"), [MAIN_PY], "{plan}");
    plan
}

/// The generations recorded so far.
fn generations_recorded(root: &Path) -> usize {
    std::fs::read_to_string(root.join(".sorcerer/state/spellbook/generations.jsonl"))
        .unwrap_or_default()
        .lines()
        .count()
}

#[test]
fn apply_writes_changed_files_the_editor_has_not_open() {
    let dir = bistro_with_touch();
    let s = served_editing(dir.path());
    let plan = plan_touch(&s);
    let reply = s.command("spellbook.apply", json!([plan["id"]]));
    assert_eq!(reply["changed"], json!([MAIN_PY]), "{reply}");
    assert_eq!(reply["saved_to_disk"], json!([MAIN_PY]), "{reply}");
    assert_eq!(reply["written"], json!(["src/bistro/lamp.py"]));
    assert!(on_disk(dir.path(), MAIN_PY).contains("from bistro.lamp import THING"));
    let edits: Vec<Message> = s
        .all_within(QUIET)
        .into_iter()
        .filter(|m| matches!(m, Message::Request(r) if r.method == "workspace/applyEdit"))
        .collect();
    assert!(edits.is_empty(), "{edits:?}");
    assert_eq!(generations_recorded(dir.path()), 1);
    s.stop();
}

#[test]
fn apply_lands_open_changed_files_in_the_editor() {
    let dir = bistro_with_touch();
    let s = served_editing(dir.path());
    let before = on_disk(dir.path(), MAIN_PY);
    s.notify(
        "textDocument/didOpen",
        json!({ "textDocument": {
            "uri": s.uri(MAIN_PY), "languageId": "", "version": 3, "text": before
        }}),
    );
    let plan = plan_touch(&s);
    let id = apply_asked(&s, &plan);
    let asked = edit_asked(&s);
    let documents = asked.params["edit"]["documentChanges"].as_array().unwrap();
    assert_eq!(
        documents
            .iter()
            .map(|d| d["textDocument"].clone())
            .collect::<Vec<_>>(),
        [json!({ "uri": s.uri(MAIN_PY), "version": 3 })]
    );
    s.reply(asked.id, json!({ "applied": true }));
    let reply = s.response(id).response_result.unwrap();
    assert_eq!(reply["changed"], json!([MAIN_PY]), "{reply}");
    assert_eq!(reply["saved_to_disk"], json!([]), "{reply}");
    assert_eq!(reply["written"], json!(["src/bistro/lamp.py"]));
    assert_eq!(on_disk(dir.path(), MAIN_PY), before);
    assert_eq!(generations_recorded(dir.path()), 1);
    s.stop();
}

/// Touch, and an import in a second module too: two changed files.
const TOUCH_TWO_TOML: &str = r#"name     = "Touch two"
language = "python"

[inputs.thing]
type   = "ident"
prompt = "The thing"

[[edits]]
create = "src/bistro/{= thing|snake =}.py"
text   = "THING = 1\n"

[[edits]]
insert = "src/bistro/main.py"
at     = "end of imports"
text   = "from bistro.{= thing|snake =} import THING"

[[edits]]
insert = "src/bistro/extra.py"
at     = "end of imports"
text   = "from bistro.{= thing|snake =} import THING"
"#;

#[test]
fn a_closed_file_changed_on_disk_stops_the_apply_before_the_editor_lands_anything() {
    let dir = bistro_project();
    support::write_generator(dir.path(), "touch_two", TOUCH_TWO_TOML, &[]);
    std::fs::write(
        dir.path().join("src/bistro/extra.py"),
        "import os\n\nX = 1\n",
    )
    .unwrap();
    let s = served_editing(dir.path());
    let before = on_disk(dir.path(), MAIN_PY);
    s.notify(
        "textDocument/didOpen",
        json!({ "textDocument": {
            "uri": s.uri(MAIN_PY), "languageId": "", "version": 3, "text": before
        }}),
    );
    let plan = s.command("spellbook.plan", json!(["touch_two", { "thing": "lamp" }]));
    assert_eq!(
        paths_with_status(&plan, "changed"),
        [MAIN_PY, "src/bistro/extra.py"],
        "{plan}"
    );
    std::fs::write(
        dir.path().join("src/bistro/extra.py"),
        "import os\n\nX = 2\n",
    )
    .unwrap();
    let reply = s.command("spellbook.apply", json!([plan["id"]]));
    assert_eq!(
        reply,
        json!({ "stop": "extra.py changed since the plan; nothing was applied: plan it again" })
    );
    let edits: Vec<Message> = s
        .all_within(QUIET)
        .into_iter()
        .filter(|m| matches!(m, Message::Request(r) if r.method == "workspace/applyEdit"))
        .collect();
    assert!(edits.is_empty(), "{edits:?}");
    assert!(!dir.path().join("src/bistro/lamp.py").exists());
    assert_eq!(generations_recorded(dir.path()), 0);
    s.stop();
}

// ---- Window slice 1, task 6: spellbook.form ----

fn form(s: &Served, given: Value, here: Value) -> Value {
    s.command("spellbook.form", json!(["shape", given, here]))
}

fn form_input<'f>(form: &'f Value, name: &str) -> &'f Value {
    form["inputs"]
        .as_array()
        .unwrap_or_else(|| panic!("{form}"))
        .iter()
        .find(|input| input["name"] == name)
        .unwrap_or_else(|| panic!("no {name} in {form}"))
}

#[test]
fn form_describes_controls_from_input_types() {
    let dir = support::bistro_with_shape();
    let s = served(dir.path());
    let reply = form(&s, json!({}), Value::Null);
    let names: Vec<&str> = reply["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|input| input["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["feature", "model", "plural", "style", "fields"]);
    let feature = form_input(&reply, "feature");
    assert_eq!(feature["control"], "menu");
    assert_eq!(feature["label"], "Feature");
    assert_eq!(feature["help"], "The feature it belongs to");
    assert_eq!(
        feature["choices"],
        json!([{ "value": "accounts" }, { "value": "billing" }])
    );
    assert_eq!(feature["allow_new"], true);
    assert_eq!(form_input(&reply, "model")["control"], "text");
    let style = form_input(&reply, "style");
    assert_eq!(style["control"], "menu");
    assert_eq!(
        style["choices"],
        json!([{ "value": "plain" }, { "value": "fancy" }])
    );
    assert_eq!(style["allow_new"], false);
    assert_eq!(style["value"], "plain");
    assert_eq!(
        (style["label"].clone(), style["help"].clone()),
        (json!("The look"), json!("The look"))
    );
    let fields = form_input(&reply, "fields");
    assert_eq!(fields["control"], "rows");
    assert_eq!(
        fields["flags"],
        json!([{ "name": "optional", "label": "Optional", "help": null }])
    );
    assert_eq!(
        fields["format"],
        "Write each as name:kind[:extra][?], separated by commas."
    );
    assert_eq!(
        fields["parts"],
        json!([
            { "name": "name", "label": "Name", "help": null, "control": "text", "required": true },
            { "name": "kind", "label": "Kind", "help": null, "control": "menu",
              "choices": [{ "value": "int" }, { "value": "ref" }, { "value": "text" }],
              "required": true },
            { "name": "extra", "label": "Extra",
              "help": "unique, or for a ref the table it points to", "control": "text",
              "suggest": [{ "value": "unique" }, { "value": "accounts" }, { "value": "billing" }],
              "required": false }
        ])
    );
    s.stop();
}

#[test]
fn form_fills_defaults_from_earlier_inputs() {
    let dir = support::bistro_with_shape();
    let s = served(dir.path());
    let plural = form_input(&form(&s, json!({ "model": "task" }), Value::Null), "plural").clone();
    assert_eq!(plural["value"], "tasks");
    assert_eq!(plural["default_uses"], json!(["model"]));
    assert_eq!(plural["problem"], Value::Null);
    s.stop();
}

#[test]
fn form_keeps_a_given_value_over_a_default() {
    let dir = support::bistro_with_shape();
    let s = served(dir.path());
    let reply = form(
        &s,
        json!({ "model": "person", "plural": "people" }),
        Value::Null,
    );
    assert_eq!(form_input(&reply, "plural")["value"], "people");
    let reply = form(
        &s,
        json!({ "model": "child", "plural": "people" }),
        Value::Null,
    );
    assert_eq!(form_input(&reply, "plural")["value"], "people");
    s.stop();
}

#[test]
fn form_marks_a_new_feature() {
    let dir = support::bistro_with_shape();
    let s = served(dir.path());
    let feature = form_input(
        &form(&s, json!({ "feature": "projects" }), Value::Null),
        "feature",
    )
    .clone();
    assert_eq!(feature["value"], "projects");
    assert_eq!(feature["new"], true);
    assert_eq!(feature["problem"], Value::Null);
    let feature = form_input(
        &form(&s, json!({ "feature": "Accounts" }), Value::Null),
        "feature",
    )
    .clone();
    assert_eq!(feature["new"], false);
    s.stop();
}

#[test]
fn form_preselects_the_feature_under_here() {
    let dir = support::bistro_with_shape();
    let s = served(dir.path());
    let here = form_input(
        &form(&s, json!({}), json!("src/f/billing/models.py")),
        "feature",
    )
    .clone();
    assert_eq!(here["value"], "billing");
    assert_eq!(here["problem"], Value::Null);
    let nowhere = form_input(&form(&s, json!({}), Value::Null), "feature").clone();
    assert_eq!(nowhere["value"], "");
    assert_eq!(nowhere["problem"], "Feature is missing");
    s.stop();
}

#[test]
fn form_reports_a_half_typed_item_as_a_problem() {
    let dir = support::bistro_with_shape();
    let s = served(dir.path());
    let reply = form(
        &s,
        json!({ "model": "task", "fields": "title:text,name:te" }),
        Value::Null,
    );
    assert_eq!(reply["inputs"].as_array().unwrap().len(), 5, "{reply}");
    let fields = form_input(&reply, "fields");
    assert_eq!(fields["value"], "title:text,name:te");
    assert_eq!(
        fields["items"],
        json!([
            { "parts": { "name": "title", "kind": "text", "extra": "" },
              "flags": { "optional": false }, "problem": null },
            { "parts": { "name": "name", "kind": "te", "extra": "" },
              "flags": { "optional": false },
              "problem": "\"te\" is not a kind: choose int, ref or text." }
        ])
    );
    assert_eq!(
        fields["problem"],
        "\"te\" is not a kind: choose int, ref or text."
    );
    s.stop();
}

// ---- VS Code parity slice 3: spellbook.formEdit ----

/// `spellbook.formEdit` on `shape` with no current file: one text or menu edit.
fn form_edit(s: &Served, given: &Value, input: &str, text: &str) -> Value {
    s.command(
        "spellbook.formEdit",
        json!(["shape", given, null, { "input": input, "text": text }]),
    )
}

/// The given a form starts from: what `spellbook.form` returns for no inputs.
fn first_given(s: &Served) -> Value {
    form(s, json!({}), Value::Null)["given"].clone()
}

/// A plan reply without its id, which differs from plan to plan.
fn without_id(plan: Value) -> Value {
    let mut plan = plan;
    plan.as_object_mut().unwrap().remove("id");
    plan
}

#[test]
fn form_edit_sets_a_text_input_and_returns_the_form_and_given() {
    let dir = support::bistro_with_shape();
    let s = served(dir.path());
    let reply = form_edit(&s, &first_given(&s), "model", "task");
    assert_eq!(
        reply["given"],
        json!({ "version": 1, "values": { "model": "task" } })
    );
    assert_eq!(form_input(&reply, "model")["value"], "task");
    assert_eq!(form_input(&reply, "plural")["value"], "tasks");
    assert_eq!(
        reply["plan_inputs"],
        json!({ "model": "task", "plural": "tasks", "style": "plain" })
    );
    s.stop();
}

#[test]
fn an_input_edited_to_empty_stays_empty_and_is_sent_empty_to_the_plan() {
    let dir = support::bistro_with_shape();
    let s = served(dir.path());
    let typed = form_edit(&s, &first_given(&s), "model", "task");
    let emptied = form_edit(&s, &typed["given"], "plural", "");
    let plural = form_input(&emptied, "plural");
    assert_eq!(plural["value"], "", "{emptied}");
    assert_eq!(plural["problem"], "Plural is missing");
    assert_eq!(emptied["plan_inputs"]["plural"], "", "{emptied}");
    assert_eq!(emptied["given"]["values"]["plural"], "");
    s.stop();
}

#[test]
fn a_default_keeps_following_until_typed_over() {
    let dir = support::bistro_with_shape();
    let s = served(dir.path());
    let task = form_edit(&s, &first_given(&s), "model", "task");
    let order = form_edit(&s, &task["given"], "model", "order");
    assert_eq!(form_input(&order, "plural")["value"], "orders");
    let typed = form_edit(&s, &order["given"], "plural", "people");
    let child = form_edit(&s, &typed["given"], "model", "child");
    assert_eq!(form_input(&child, "plural")["value"], "people");
    assert_eq!(child["plan_inputs"]["plural"], "people");
    s.stop();
}

#[test]
fn plan_inputs_is_what_spellbook_plan_accepts() {
    let dir = support::bistro_with_shape();
    let s = served(dir.path());
    let edits = [
        ("feature", "accounts"),
        ("model", "task"),
        ("fields", "title:text"),
    ];
    let reply = edits.iter().fold(
        json!({ "given": first_given(&s) }),
        |reply, (input, text)| form_edit(&s, &reply["given"], input, text),
    );
    let from_form = s.command("spellbook.plan", json!(["shape", reply["plan_inputs"]]));
    assert_eq!(from_form.get("stop"), None, "{from_form}");
    let typed = s.command(
        "spellbook.plan",
        json!(["shape", { "feature": "accounts", "model": "task", "fields": "title:text" }]),
    );
    assert_eq!(without_id(from_form), without_id(typed));
    s.stop();
}

#[test]
fn the_form_reply_carries_given_and_plan_inputs() {
    let dir = support::bistro_with_shape();
    let s = served(dir.path());
    let reply = form(&s, json!({ "model": "task", "plural": "" }), Value::Null);
    assert_eq!(
        reply["given"],
        json!({ "version": 1, "values": { "model": "task", "plural": "" } })
    );
    assert_eq!(
        reply["plan_inputs"],
        json!({ "model": "task", "plural": "", "style": "plain" })
    );
    assert_eq!(form_input(&reply, "plural")["value"], "");
    s.stop();
}

#[test]
fn a_root_preselected_from_here_is_in_plan_inputs() {
    let dir = model_project_with_peek();
    let s = served(dir.path());
    let reply = s.command("spellbook.form", json!(["peek", {}, WORKOUT]));
    assert_eq!(reply["given"], json!({ "version": 1, "values": {} }));
    assert_eq!(reply["plan_inputs"], json!({ "root": "Workout" }));
    s.stop();
}

/// A generator whose defaults lean on the timestamp the plan issues: `stamp` reads it, `file`
/// reads `stamp`, `path` reads `file`.
const STAMPED_TOML: &str = r#"name     = "Stamped"
language = "python"

[inputs.stamp]
type    = "text"
prompt  = "The stamp"
default = "m{= timestamp =}"

[inputs.file]
type    = "text"
prompt  = "The file"
default = "{= stamp =}_init"

[inputs.path]
type    = "text"
prompt  = "The path"
default = "src/bistro/{= file =}.py"

[[edits]]
create = "{= path =}"
text   = ""
"#;

/// bistro with the `stamped` generator, served.
fn served_stamped(dir: &TempDir) -> Served {
    support::write_generator(dir.path(), "stamped", STAMPED_TOML, &[]);
    served(dir.path())
}

#[test]
fn a_default_the_plan_fills_from_its_timestamp_is_left_to_the_plan() {
    let dir = bistro_project();
    let s = served_stamped(&dir);
    let reply = s.command("spellbook.form", json!(["stamped", {}, null]));
    // the form has no timestamp: the plan issues one, so the value is not frozen here
    assert_eq!(reply["plan_inputs"].get("stamp"), None, "{reply}");
    let plan = s.command("spellbook.plan", json!(["stamped", reply["plan_inputs"]]));
    assert_eq!(plan["inputs"]["stamp"], "m20261122120000", "{plan}");
    s.stop();
}

#[test]
fn a_default_reading_a_timestamp_default_is_left_to_the_plan() {
    let dir = bistro_project();
    let s = served_stamped(&dir);
    let reply = s.command("spellbook.form", json!(["stamped", {}, null]));
    // file reads stamp, path reads file: the form fills both over an empty stamp
    assert_eq!(reply["plan_inputs"], json!({}), "{reply}");
    let from_form = s.command("spellbook.plan", json!(["stamped", reply["plan_inputs"]]));
    let alone = s.command("spellbook.plan", json!(["stamped", {}]));
    assert_eq!(
        from_form["inputs"]["file"], "m20261122120000_init",
        "{from_form}"
    );
    assert_eq!(without_id(from_form), without_id(alone));
    s.stop();
}

#[test]
fn a_default_reading_an_edited_input_is_sent() {
    let dir = bistro_project();
    let s = served_stamped(&dir);
    let reply = s.command(
        "spellbook.formEdit",
        json!(["stamped", {}, null, { "input": "stamp", "text": "m1" }]),
    );
    assert_eq!(
        reply["plan_inputs"],
        json!({ "stamp": "m1", "file": "m1_init", "path": "src/bistro/m1_init.py" })
    );
    s.stop();
}

#[test]
fn a_built_in_sent_back_in_the_given_is_not_frozen_into_the_plan() {
    let dir = bistro_project();
    let s = served_stamped(&dir);
    let reply = s.command(
        "spellbook.formEdit",
        json!(["stamped", { "version": 1, "values": { "timestamp": "1" } }, null,
               { "input": "path", "text": "x" }]),
    );
    assert_eq!(reply["plan_inputs"], json!({ "path": "x" }), "{reply}");
    assert_eq!(
        reply["given"],
        json!({ "version": 1, "values": { "path": "x" } })
    );
    s.stop();
}

#[test]
fn an_empty_lua_given_is_the_form_before_any_edit() {
    let dir = bistro_project();
    let s = served_stamped(&dir);
    let reply = s.command(
        "spellbook.formEdit",
        json!(["stamped", [], null, { "input": "stamp", "text": "m1" }]),
    );
    assert_eq!(reply["plan_inputs"]["stamp"], "m1", "{reply}");
    let reply = s.command(
        "spellbook.formEdit",
        json!(["stamped", { "version": 1, "values": [] }, null, { "input": "stamp", "text": "m1" }]),
    );
    assert_eq!(reply["plan_inputs"]["stamp"], "m1", "{reply}");
    s.stop();
}

#[test]
fn a_given_of_another_version_is_refused_with_a_sentence() {
    let dir = support::bistro_with_shape();
    let s = served(dir.path());
    let reply = form_edit(&s, &json!({ "version": 2, "values": {} }), "model", "task");
    assert_eq!(
        reply["stop"],
        "This form was drawn by another spellbook: open the generator again."
    );
    s.stop();
}

#[test]
fn an_unknown_edit_is_a_malformed_command() {
    let dir = support::bistro_with_shape();
    let s = served(dir.path());
    let given = first_given(&s);
    let id = s.request(
        "workspace/executeCommand",
        json!({ "command": "spellbook.formEdit",
                "arguments": ["shape", given, null,
                              { "input": "fields", "colour": "red" }] }),
    );
    let error = s.response(id).response_result.expect_err("an error");
    assert!(error.message.contains("edit"), "{}", error.message);
    s.stop();
}

#[test]
fn an_edit_of_an_input_the_generator_lacks_is_a_malformed_command() {
    let dir = support::bistro_with_shape();
    let s = served(dir.path());
    let given = first_given(&s);
    let id = s.request(
        "workspace/executeCommand",
        json!({ "command": "spellbook.formEdit",
                "arguments": ["shape", given, null, { "input": "modle", "text": "x" }] }),
    );
    let error = s.response(id).response_result.expect_err("an error");
    assert_eq!(error.message, "the generator shape has no input modle");
    s.stop();
}

#[test]
fn the_form_given_holds_only_the_generators_inputs() {
    let dir = support::bistro_with_shape();
    let s = served(dir.path());
    let reply = form(
        &s,
        json!({ "model": "task", "project": "other", "timestamp": "1" }),
        Value::Null,
    );
    assert_eq!(
        reply["given"],
        json!({ "version": 1, "values": { "model": "task" } })
    );
    s.stop();
}

#[test]
fn the_handshake_announces_form_edit() {
    let dir = bistro_project();
    let s = served(dir.path());
    let caps = s.handshake.borrow()["capabilities"].clone();
    let commands = caps["executeCommandProvider"]["commands"].clone();
    assert!(
        commands
            .as_array()
            .unwrap()
            .contains(&json!("spellbook.formEdit")),
        "{commands}"
    );
    s.stop();
}

// ---- VS Code parity slice 4: the row, tick box and tables edits of spellbook.formEdit ----

/// `spellbook.formEdit` on any generator with no current file.
fn edited(s: &Served, generator: &str, given: &Value, edit: Value) -> Value {
    s.command("spellbook.formEdit", json!([generator, given, null, edit]))
}

/// The given of `spellbook.form` for these inputs, on any generator.
fn given_of(s: &Served, generator: &str, inputs: Value) -> Value {
    s.command("spellbook.form", json!([generator, inputs, null]))["given"].clone()
}

/// The `table` generator's form with `model = task` and these fields.
fn fields_given(s: &Served, fields: &str) -> Value {
    given_of(s, "table", json!({ "model": "task", "fields": fields }))
}

#[test]
fn a_part_edit_rewrites_only_that_row() {
    let dir = support::bistro_with_fields();
    let s = served(dir.path());
    let given = fields_given(&s, "title:text:unique, owner:ref ,notes:text?");
    let reply = edited(
        &s,
        "table",
        &given,
        json!({ "input": "fields", "row": 1, "part": "kind", "text": "int" }),
    );
    assert_eq!(
        reply["given"]["values"]["fields"], "title:text:unique,owner:int,notes:text?",
        "{reply}"
    );
    let fields = form_input(&reply, "fields");
    assert_eq!(fields["items"][1]["parts"]["kind"], "int");
    assert_eq!(fields["problem"], Value::Null);
    assert_eq!(
        reply["plan_inputs"]["fields"],
        "title:text:unique,owner:int,notes:text?"
    );
    s.stop();
}

#[test]
fn an_item_the_server_could_not_read_survives_a_row_edit() {
    let dir = support::bistro_with_fields();
    let s = served(dir.path());
    let given = fields_given(&s, "title:text,due:dat:x:y:z,notes:text");
    let reply = edited(
        &s,
        "table",
        &given,
        json!({ "input": "fields", "row": 0, "part": "name", "text": "heading" }),
    );
    assert_eq!(
        reply["given"]["values"]["fields"],
        "heading:text,due:dat:x:y:z,notes:text"
    );
    assert_eq!(
        form_input(&reply, "fields")["items"][1]["problem"],
        "\"due:dat:x:y:z\" has too many parts."
    );
    s.stop();
}

#[test]
fn a_flag_edit_writes_the_flag_word_and_optional_as_question_mark() {
    let dir = support::bistro_with_fields();
    let s = served(dir.path());
    let flag = |given: &Value, flag: &str, on: bool| {
        edited(
            &s,
            "table",
            given,
            json!({ "input": "fields", "row": 0, "flag": flag, "on": on }),
        )
    };
    let unique = flag(&fields_given(&s, "title:text"), "unique", true);
    assert_eq!(unique["given"]["values"]["fields"], "title:text:unique");
    let optional = flag(&unique["given"], "optional", true);
    assert_eq!(optional["given"]["values"]["fields"], "title:text:unique?");
    let not_unique = flag(&optional["given"], "unique", false);
    assert_eq!(not_unique["given"]["values"]["fields"], "title:text?");
    assert_eq!(
        form_input(&not_unique, "fields")["items"][0]["flags"],
        json!({ "unique": false, "optional": true })
    );
    s.stop();
}

#[test]
fn add_row_then_a_part_edit_adds_an_item() {
    let dir = support::bistro_with_fields();
    let s = served(dir.path());
    let given = given_of(&s, "table", json!({ "model": "task" }));
    let added = edited(
        &s,
        "table",
        &given,
        json!({ "input": "fields", "add_row": true }),
    );
    let fields = form_input(&added, "fields");
    assert_eq!(
        fields["items"],
        json!([{ "parts": { "name": "", "kind": "", "target": "" },
                 "flags": { "unique": false, "optional": false }, "problem": null }]),
        "{added}"
    );
    assert_eq!(
        added["plan_inputs"]["fields"], "",
        "a blank row is not sent"
    );
    let named = edited(
        &s,
        "table",
        &added["given"],
        json!({ "input": "fields", "row": 0, "part": "name", "text": "title" }),
    );
    let typed = edited(
        &s,
        "table",
        &named["given"],
        json!({ "input": "fields", "row": 0, "part": "kind", "text": "text" }),
    );
    assert_eq!(typed["given"]["values"]["fields"], "title:text");
    let second = edited(
        &s,
        "table",
        &typed["given"],
        json!({ "input": "fields", "add_row": true }),
    );
    assert_eq!(
        form_input(&second, "fields")["items"][1]["parts"]["name"],
        ""
    );
    assert_eq!(form_input(&second, "fields")["problem"], Value::Null);
    assert_eq!(second["plan_inputs"]["fields"], "title:text");
    let due = edited(
        &s,
        "table",
        &second["given"],
        json!({ "input": "fields", "row": 1, "part": "name", "text": "due" }),
    );
    assert_eq!(due["given"]["values"]["fields"], "title:text,due");
    s.stop();
}

#[test]
fn remove_row_drops_the_item() {
    let dir = support::bistro_with_fields();
    let s = served(dir.path());
    let given = fields_given(&s, "a:text,b:int,c:text");
    let reply = edited(
        &s,
        "table",
        &given,
        json!({ "input": "fields", "remove_row": 1 }),
    );
    assert_eq!(reply["given"]["values"]["fields"], "a:text,c:text");
    let last = edited(
        &s,
        "table",
        &fields_given(&s, "a:text"),
        json!({ "input": "fields", "remove_row": 0 }),
    );
    assert_eq!(last["given"]["values"]["fields"], "");
    assert_eq!(last["plan_inputs"]["fields"], "");
    s.stop();
}

#[test]
fn a_cell_applies_when_does_not_hold_is_left_empty() {
    let dir = support::bistro_with_fields();
    let s = served(dir.path());
    let kind = |fields: &str, kind: &str| {
        edited(
            &s,
            "table",
            &fields_given(&s, fields),
            json!({ "input": "fields", "row": 0, "part": "kind", "text": kind }),
        )
    };
    // Points to applies to a ref alone, Unique to text and int alone
    assert_eq!(
        kind("owner:ref:tables", "text")["given"]["values"]["fields"],
        "owner:text"
    );
    assert_eq!(
        kind("title:text:unique", "bool")["given"]["values"]["fields"],
        "title:bool"
    );
    assert_eq!(
        kind("title:text:unique", "int")["given"]["values"]["fields"],
        "title:int:unique"
    );
    s.stop();
}

#[test]
fn a_part_that_cannot_be_written_in_a_row_answers_a_stop_sentence() {
    let dir = support::bistro_with_fields();
    let s = served(dir.path());
    let reply = edited(
        &s,
        "table",
        &fields_given(&s, "title:text"),
        json!({ "input": "fields", "row": 0, "part": "name", "text": "a,b" }),
    );
    assert_eq!(
        reply["stop"],
        "\"a,b\" cannot be written in a row: use letters, digits and _."
    );
    s.stop();
}

/// The verbs generator's given over Workout, whose methods are `add_entry` and `log_set`.
fn verbs_given(s: &Served) -> Value {
    given_of(s, "verbs", json!({ "root": "Workout" }))
}

fn pick(s: &Served, given: &Value, index: usize, on: bool) -> Value {
    edited(
        s,
        "verbs",
        given,
        json!({ "input": "methods", "pick": index, "on": on }),
    )
}

#[test]
fn ticking_and_unticking_picks_writes_the_comma_list() {
    let dir = model_project_with_verbs();
    let s = served(dir.path());
    let unticked = pick(&s, &verbs_given(&s), 0, false);
    assert_eq!(
        unticked["given"]["values"]["methods"], "log_set",
        "{unticked}"
    );
    assert_eq!(form_input(&unticked, "methods")["value"], "log_set");
    let ticked = pick(&s, &unticked["given"], 0, true);
    assert_eq!(
        ticked["given"]["values"]["methods"], "add_entry,log_set",
        "the model's order"
    );
    assert_eq!(ticked["plan_inputs"]["methods"], "add_entry,log_set");
    s.stop();
}

#[test]
fn unticking_every_box_sends_empty() {
    let dir = model_project_with_verbs();
    let s = served(dir.path());
    let one = pick(&s, &verbs_given(&s), 1, false);
    let none = pick(&s, &one["given"], 0, false);
    assert_eq!(none["given"]["values"]["methods"], "");
    assert_eq!(none["plan_inputs"]["methods"], "", "{none}");
    s.stop();
}

#[test]
fn a_made_pick_cannot_be_ticked() {
    let dir = model_project_with_verbs();
    write_file(dir.path(), "verbs/workouts/log_set.txt", "made\n");
    let s = served(dir.path());
    let reply = pick(&s, &verbs_given(&s), 1, true);
    assert_eq!(
        reply["stop"],
        "\"log_set\" is made already, so it cannot be ticked."
    );
    s.stop();
}

/// The stow generator's given over Workout.
fn stow_given(s: &Served) -> Value {
    given_of(s, "stow", json!({ "root": "Workout" }))
}

fn stow_edit(s: &Served, given: &Value, edit: Value) -> Value {
    edited(s, "stow", given, edit)
}

#[test]
fn rename_then_put_back_returns_the_proposed_name() {
    let dir = model_project_with_stow();
    let s = served(dir.path());
    let renamed = stow_edit(
        &s,
        &stow_given(&s),
        json!({ "input": "tables",
                "rename": { "address": "Workout.entries", "name": "workout_entries" } }),
    );
    assert_eq!(
        renamed["given"]["values"]["tables"],
        "Workout.entries=workout_entries"
    );
    let tables = form_input(&renamed, "tables");
    assert_eq!(
        form_table(tables, "Workout.entries")["name"],
        "workout_entries"
    );
    assert_eq!(form_table(tables, "Workout.entries")["status"], "renamed");
    let back = stow_edit(
        &s,
        &renamed["given"],
        json!({ "input": "tables", "put_back": "Workout.entries" }),
    );
    let tables = form_input(&back, "tables");
    assert_eq!(form_table(tables, "Workout.entries")["name"], "entries");
    assert_eq!(form_table(tables, "Workout.entries")["status"], "rule");
    assert_eq!(back["given"]["values"]["tables"], "");
    s.stop();
}

#[test]
fn put_back_over_a_rename_from_the_record_gives_the_proposed_name() {
    let dir = model_project_with_stow();
    let rig = PlanRig::new(dir.path());
    let plan = rig
        .plan(
            "stow",
            &[
                ("root", "Workout"),
                ("tables", "Workout.entries=workout_entries"),
            ],
        )
        .unwrap();
    rig.apply(plan);
    let s = served(dir.path());
    let given = stow_given(&s);
    let entries = {
        let tables = tables_form(&s, json!({ "root": "Workout" }));
        form_table(&tables, "Workout.entries").clone()
    };
    assert_eq!(entries["status"], "from the record", "{entries}");
    let back = stow_edit(
        &s,
        &given,
        json!({ "input": "tables", "put_back": "Workout.entries" }),
    );
    assert_eq!(back["given"]["values"]["tables"], "Workout.entries=entries");
    let tables = form_input(&back, "tables");
    assert_eq!(form_table(tables, "Workout.entries")["name"], "entries");
    s.stop();
}

#[test]
fn a_judgement_is_kept_as_an_address_pair() {
    let dir = model_project_with_stow();
    let s = served(dir.path());
    let judged = stow_edit(
        &s,
        &stow_given(&s),
        json!({ "input": "tables",
                "judge": { "address": "Workout.entries.sets.weight", "value": "table" } }),
    );
    assert_eq!(
        judged["given"]["values"]["tables"],
        "Workout.entries.sets.weight=table"
    );
    let sets = form_table(form_input(&judged, "tables"), "Workout.entries.sets");
    assert_eq!(sets["judgements"][0]["choice"], "table");
    let renamed = stow_edit(
        &s,
        &judged["given"],
        json!({ "input": "tables",
                "rename": { "address": "Workout.entries.sets.weight#table", "name": "set_weights" } }),
    );
    assert_eq!(
        renamed["given"]["values"]["tables"],
        "Workout.entries.sets.weight=table,Workout.entries.sets.weight#table=set_weights"
    );
    let other_name = stow_edit(
        &s,
        &renamed["given"],
        json!({ "input": "tables",
                "rename": { "address": "Workout.entries", "name": "workout_entries" } }),
    );
    let table_again = stow_edit(
        &s,
        &other_name["given"],
        json!({ "input": "tables",
                "judge": { "address": "Workout.entries.sets.weight", "value": "table" } }),
    );
    assert_eq!(
        table_again["given"]["values"]["tables"],
        "Workout.entries.sets.weight=table,Workout.entries.sets.weight#table=set_weights,\
         Workout.entries=workout_entries",
        "a judgement changed again keeps its place"
    );
    s.stop();
}

/// The stow form after `Workout.entries.sets.weight` is judged `table` and that table renamed
/// `set_weights`.
fn weight_judged_a_table_and_renamed(s: &Served) -> Value {
    let judged = stow_edit(
        s,
        &stow_given(s),
        json!({ "input": "tables",
                "judge": { "address": "Workout.entries.sets.weight", "value": "table" } }),
    );
    stow_edit(
        s,
        &judged["given"],
        json!({ "input": "tables",
                "rename": { "address": "Workout.entries.sets.weight#table", "name": "set_weights" } }),
    )
}

#[test]
fn a_judgement_put_back_to_inline_drops_the_name_given_its_table() {
    let dir = model_project_with_stow();
    let s = served(dir.path());
    let renamed = weight_judged_a_table_and_renamed(&s);
    let inline = stow_edit(
        &s,
        &renamed["given"],
        json!({ "input": "tables",
                "judge": { "address": "Workout.entries.sets.weight", "value": "inline" } }),
    );
    assert_eq!(
        inline["given"]["values"]["tables"], "Workout.entries.sets.weight=inline",
        "{inline}"
    );
    assert_eq!(
        inline["plan_inputs"]["tables"],
        "Workout.entries.sets.weight=inline"
    );
    let tables = form_input(&inline, "tables");
    assert!(tables["tables"].is_array(), "{tables}");
    s.stop();
}

/// The stow form after this rename of `Workout.entries`, from the form before any edit.
fn entries_renamed(s: &Served, name: &str) -> Value {
    stow_edit(
        s,
        &stow_given(s),
        json!({ "input": "tables",
                "rename": { "address": "Workout.entries", "name": name } }),
    )
}

#[test]
fn a_rename_the_layout_refuses_is_a_stop_and_the_given_is_unchanged() {
    let dir = model_project_with_stow();
    let s = served(dir.path());
    for name in ["workout logs", "Logs", "workouts"] {
        let reply = entries_renamed(&s, name);
        assert!(reply["stop"].is_string(), "{name}: {reply}");
        assert_eq!(reply.get("given"), None, "{name}: {reply}");
    }
    assert_eq!(
        entries_renamed(&s, "workouts")["stop"],
        "Workout.entries=workouts: Workout is already the table workouts; a table name is used once"
    );
    s.stop();
}

#[test]
fn a_rename_of_an_address_no_row_has_is_a_stop() {
    let dir = model_project_with_stow();
    let s = served(dir.path());
    let reply = stow_edit(
        &s,
        &stow_given(&s),
        json!({ "input": "tables", "rename": { "address": "Nope.x", "name": "y" } }),
    );
    assert!(reply["stop"].is_string(), "{reply}");
    assert_eq!(reply.get("given"), None, "{reply}");
    s.stop();
}

#[test]
fn a_judgement_that_is_no_choice_is_a_malformed_command() {
    let dir = model_project_with_stow();
    let s = served(dir.path());
    let given = stow_given(&s);
    let id = s.request(
        "workspace/executeCommand",
        json!({ "command": "spellbook.formEdit",
                "arguments": ["stow", given, null,
                              { "input": "tables",
                                "judge": { "address": "Workout.entries.sets.weight",
                                           "value": "logs" } }] }),
    );
    let error = s.response(id).response_result.expect_err("an error");
    assert_eq!(error.message, "a judgement is inline or table, not logs");
    s.stop();
}

#[test]
fn put_back_twice_keeps_the_proposed_name() {
    let dir = model_project_with_stow();
    let rig = PlanRig::new(dir.path());
    let plan = rig
        .plan(
            "stow",
            &[
                ("root", "Workout"),
                ("tables", "Workout.entries=workout_entries"),
            ],
        )
        .unwrap();
    rig.apply(plan);
    let s = served(dir.path());
    let put_back = json!({ "input": "tables", "put_back": "Workout.entries" });
    let once = stow_edit(&s, &stow_given(&s), put_back.clone());
    let twice = stow_edit(&s, &once["given"], put_back);
    let entries = form_table(form_input(&twice, "tables"), "Workout.entries").clone();
    assert_eq!(entries["name"], "entries", "{entries}");
    assert_eq!(
        twice["given"]["values"]["tables"],
        "Workout.entries=entries"
    );
    s.stop();
}

#[test]
fn put_back_of_a_rename_over_the_record_gives_the_proposed_name() {
    let dir = model_project_with_stow();
    let rig = PlanRig::new(dir.path());
    let plan = rig
        .plan(
            "stow",
            &[
                ("root", "Workout"),
                ("tables", "Workout.entries=workout_entries"),
            ],
        )
        .unwrap();
    rig.apply(plan);
    let s = served(dir.path());
    let renamed = stow_edit(
        &s,
        &stow_given(&s),
        json!({ "input": "tables",
                "rename": { "address": "Workout.entries", "name": "logs" } }),
    );
    let back = stow_edit(
        &s,
        &renamed["given"],
        json!({ "input": "tables", "put_back": "Workout.entries" }),
    );
    let entries = form_table(form_input(&back, "tables"), "Workout.entries").clone();
    assert_eq!(entries["name"], "entries", "{entries}");
    assert_eq!(back["given"]["values"]["tables"], "Workout.entries=entries");
    s.stop();
}

#[test]
fn a_rename_to_the_proposed_name_is_a_put_back() {
    let dir = model_project_with_stow();
    let s = served(dir.path());
    let renamed = entries_renamed(&s, "workout_entries");
    let same = stow_edit(
        &s,
        &renamed["given"],
        json!({ "input": "tables",
                "rename": { "address": "Workout.entries", "name": "entries" } }),
    );
    assert_eq!(same["given"]["values"]["tables"], "", "{same}");
    assert_eq!(
        form_table(form_input(&same, "tables"), "Workout.entries")["status"],
        "rule"
    );
    s.stop();
}

#[test]
fn an_index_past_the_end_answers_a_stop_sentence() {
    let dir = support::bistro_with_fields();
    let s = served(dir.path());
    let given = fields_given(&s, "title:text,due:int");
    let part = edited(
        &s,
        "table",
        &given,
        json!({ "input": "fields", "row": 2, "part": "name", "text": "x" }),
    );
    assert_eq!(part["stop"], "Fields has no row 3: it has 2.");
    let removed = edited(
        &s,
        "table",
        &given,
        json!({ "input": "fields", "remove_row": 5 }),
    );
    assert_eq!(removed["stop"], "Fields has no row 6: it has 2.");
    let far = edited(
        &s,
        "table",
        &given,
        json!({ "input": "fields", "row": usize::MAX, "flag": "unique", "on": true }),
    );
    assert_eq!(
        far["stop"],
        format!("Fields has no row {}: it has 2.", usize::MAX)
    );
    s.stop();

    let dir = model_project_with_verbs();
    let s = served(dir.path());
    let reply = pick(&s, &verbs_given(&s), 2, true);
    assert_eq!(reply["stop"], "Methods has no box 3: it has 2.");
    let far = pick(&s, &verbs_given(&s), usize::MAX, true);
    assert_eq!(
        far["stop"],
        format!("Methods has no box {}: it has 2.", usize::MAX)
    );
    s.stop();
}

#[test]
fn an_edit_that_does_not_fit_its_input_is_a_malformed_command() {
    let dir = support::bistro_with_fields();
    let s = served(dir.path());
    let given = fields_given(&s, "title:text");
    let refused = |edit: Value| {
        let id = s.request(
            "workspace/executeCommand",
            json!({ "command": "spellbook.formEdit", "arguments": ["table", given, null, edit] }),
        );
        s.response(id)
            .response_result
            .expect_err("an error")
            .message
    };
    assert_eq!(
        refused(json!({ "input": "model", "add_row": true })),
        "the input model is not a list"
    );
    assert_eq!(
        refused(json!({ "input": "fields", "row": 0, "part": "colour", "text": "red" })),
        "the list fields has no part colour"
    );
    assert_eq!(
        refused(json!({ "input": "fields", "row": 0, "flag": "shiny", "on": true })),
        "the list fields has no flag shiny"
    );
    assert_eq!(
        refused(json!({ "input": "fields", "pick": 0, "on": true })),
        "the input fields is not tick boxes"
    );
    assert_eq!(
        refused(json!({ "input": "fields", "put_back": "Workout" })),
        "the input fields is not a tables input"
    );
    s.stop();
}

// ---- Slice 1.1: the form in full words ----

#[test]
fn form_describes_flags_applies_when_label_choices_and_item_problems() {
    let dir = support::bistro_with_fields();
    let s = served(dir.path());
    let reply = s.command(
        "spellbook.form",
        json!([
            "table",
            { "model": "task", "fields": "title:text:unique,owner:ref,notes:text?" },
            null
        ]),
    );
    let fields = form_input(&reply, "fields");
    assert_eq!(fields["help"], "The fields each model has, one per row.");
    assert_eq!(
        fields["format"],
        "Write each as name:kind[:target][:unique][?], separated by commas."
    );
    assert_eq!(
        fields["flags"],
        json!([
            { "name": "unique", "word": "unique", "label": "Unique",
              "help": "No two of your rows may have the same value here.",
              "applies_when": { "kind": ["text", "int"] } },
            { "name": "optional", "label": "Optional", "help": "The field may be left empty." }
        ])
    );
    let parts = fields["parts"].as_array().unwrap();
    assert_eq!(
        parts[1]["choices"],
        json!([
            { "value": "bool", "label": "bool: yes or no" },
            { "value": "int", "label": "int: a whole number" },
            { "value": "ref", "label": "reference: points to a row in another table" },
            { "value": "text", "label": "text: words" }
        ])
    );
    assert_eq!(parts[2]["label"], "Points to");
    assert_eq!(parts[2]["applies_when"], json!({ "kind": ["ref"] }));
    assert_eq!(parts[2]["required"], true);
    assert_eq!(parts[0].get("applies_when"), None);
    assert_eq!(
        fields["items"],
        json!([
            { "parts": { "name": "title", "kind": "text", "target": "" },
              "flags": { "unique": true, "optional": false }, "problem": null },
            { "parts": { "name": "owner", "kind": "ref", "target": "" },
              "flags": { "unique": false, "optional": false },
              "problem": "Choose what \"owner\" points to." },
            { "parts": { "name": "notes", "kind": "text", "target": "" },
              "flags": { "unique": false, "optional": true }, "problem": null }
        ])
    );
    assert_eq!(fields["problem"], "Choose what \"owner\" points to.");
    s.stop();
}

// ---- the domain model: spellbook.model and the what-I-read action ----

const WORKOUT: &str = "src/features/workouts/domain/workout.rs";
const WORKOUT_HEAD: &str =
    "Root        Workout                 src/features/workouts/domain/workout.rs";

/// The titles and commands of the code actions on a file's first line.
fn action_titles(s: &Served, relative: &str) -> Vec<String> {
    code_actions(s, relative, 0)
        .iter()
        .map(|action| action["title"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn model_command_replies_the_datum_and_lines() {
    let dir = model_project();
    let s = served(dir.path());
    let reply = s.command("spellbook.model", json!(["Workout"]));
    assert_eq!(reply["aggregate"]["name"], "Workout");
    assert_eq!(reply["aggregate"]["owner"], "owner");
    assert_eq!(reply["lines"][0], WORKOUT_HEAD);
    assert_eq!(reply["problems"], json!([]));

    let by_path = s.command("spellbook.model", json!([WORKOUT, false]));
    assert_eq!(by_path["aggregate"]["name"], "Workout");

    let unknown = s.command("spellbook.model", json!(["Nope"]));
    assert_eq!(
        unknown["stop"],
        "no aggregate is named \"Nope\" (spellbook model lists them)"
    );
    s.stop();
}

#[test]
fn model_command_without_model_toml_says_so() {
    let dir = bistro_project();
    let s = served(dir.path());
    let reply = s.command("spellbook.model", json!(["Workout"]));
    assert_eq!(
        reply["stop"],
        "this project has no .sorcerer/spellbook/model.toml: the pack declares where aggregates live"
    );
    s.stop();
}

#[test]
fn model_command_with_show_sends_show_message() {
    let dir = model_project();
    let s = served(dir.path());
    let reply = s.command("spellbook.model", json!([WORKOUT, true]));
    assert_eq!(reply["lines"][0], WORKOUT_HEAD);
    let shown = s
        .wait_for(
            WAIT,
            |m| matches!(m, Message::Notification(n) if n.method == "window/showMessage"),
        )
        .expect("the screen shown");
    let Message::Notification(note) = shown else {
        unreachable!()
    };
    assert_eq!(note.params["type"], 3);
    let message = note.params["message"].as_str().unwrap();
    assert!(message.starts_with(WORKOUT_HEAD), "{message}");
    assert!(
        message.contains("  methods   add_entry(exercise)"),
        "{message}"
    );

    let quiet = s.command("spellbook.model", json!([WORKOUT, false]));
    assert_eq!(quiet["lines"][0], WORKOUT_HEAD);
    assert!(
        s.wait_for(
            QUIET,
            |m| matches!(m, Message::Notification(n) if n.method == "window/showMessage")
        )
        .is_none()
    );
    s.stop();
}

#[test]
fn model_command_reads_the_unsaved_buffer() {
    let dir = model_project();
    let s = served(dir.path());
    s.open(WORKOUT);
    let edited = WORKOUT_RS.replace(
        "    notes: Option<String>,\n",
        "    notes: Option<String>,\n    rating: u32,\n",
    );
    s.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": s.uri(WORKOUT), "version": 2 },
                "contentChanges": [{ "text": edited }] }),
    );
    let reply = s.command("spellbook.model", json!(["Workout"]));
    let values: Vec<&str> = reply["aggregate"]["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|field| field["name"].as_str().unwrap())
        .collect();
    assert_eq!(values, ["performed_on", "notes", "rating"]);
    s.stop();
}

#[test]
fn code_action_in_an_aggregate_file_offers_what_i_read() {
    let dir = model_project();
    let s = served(dir.path());
    let actions = code_actions(&s, WORKOUT, 12);
    assert_eq!(actions.len(), 1, "{actions:#?}");
    assert_eq!(actions[0]["title"], "Spellbook: what I read in Workout");
    assert_eq!(actions[0]["kind"], "");
    assert_eq!(actions[0]["command"]["command"], "spellbook.model");
    assert_eq!(actions[0]["command"]["arguments"], json!([WORKOUT, true]));

    let asking_for = |only: Value| {
        let id = s.request(
            "textDocument/codeAction",
            json!({
                "textDocument": { "uri": s.uri(WORKOUT) },
                "range": { "start": { "line": 0, "character": 0 },
                           "end": { "line": 0, "character": 0 } },
                "context": { "diagnostics": [], "only": only },
            }),
        );
        let reply = s.response(id).response_result.unwrap();
        reply.as_array().unwrap().len()
    };
    assert_eq!(asking_for(json!(["source"])), 1);
    assert_eq!(asking_for(json!([""])), 1);
    assert_eq!(asking_for(json!(["quickfix"])), 0);
    s.stop();
}

#[test]
fn code_action_in_a_file_with_two_roots_says_why() {
    let dir = model_project();
    write_file(
        dir.path(),
        WORKOUT,
        &format!("{WORKOUT_RS}\npub struct Plan {{ id: PlanId }}\n"),
    );
    let s = served(dir.path());
    let actions = code_actions(&s, WORKOUT, 0);
    assert_eq!(
        actions[0]["title"],
        "Spellbook: why workout.rs is not read as an aggregate"
    );
    assert_eq!(actions[0]["command"]["arguments"], json!([WORKOUT, true]));
    let reply = s.command("spellbook.model", json!([WORKOUT, false]));
    assert_eq!(
        reply["not_aggregate"],
        "holds two roots, Workout and Plan: keep one aggregate per file"
    );
    assert_eq!(reply["path"], WORKOUT);
    s.stop();
}

#[test]
fn code_actions_outside_the_roots_glob_offer_no_model_action() {
    let dir = model_project();
    write_file(dir.path(), "src/main.rs", "fn main() {}\n");
    let s = served(dir.path());
    assert!(action_titles(&s, "src/features/workouts/domain/mod.rs").is_empty());
    assert!(action_titles(&s, "src/features/accounts/domain/user.rs").is_empty());
    assert!(action_titles(&s, "src/main.rs").is_empty());
    s.stop();
    let bare = bistro_project();
    let s = served(bare.path());
    assert!(action_titles(&s, MAIN).is_empty());
    s.stop();
}

#[test]
fn quick_fixes_still_come_first() {
    let dir = bistro_with_the_fix();
    write_file(
        dir.path(),
        ".sorcerer/spellbook/model.toml",
        "roots = \"src/bistro/{feature}/commands/*.py\"\nid = \"{= name =}Id\"\nreference = \"{= target =}Id\"\nkinds = { table = \"kinds\", type = \"python\" }\n",
    );
    write_file(
        dir.path(),
        ".sorcerer/spellbook/tables.toml",
        "[kinds.text]\npython = \"str\"\n",
    );
    let s = served_with_the_finding(dir.path());
    let titles: Vec<String> = code_actions(&s, CLOSE_TABLE_PATH, 3)
        .iter()
        .map(|action| action["title"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        titles,
        [
            "spellbook: Use a port the service has",
            "spellbook: Add a port and use it",
            "Spellbook: why close_table.py is not read as an aggregate",
        ]
    );
    s.stop();
}

// ---- a root input in the form ----

#[test]
fn form_preselects_the_root_of_here() {
    let dir = model_project_with_peek();
    let s = served(dir.path());
    let reply = s.command("spellbook.form", json!(["peek", {}, WORKOUT]));
    let root = form_input(&reply, "root");
    assert_eq!(root["control"], "menu");
    assert_eq!(
        root["choices"],
        json!([
            { "value": "Exercise", "label": "exercises · Exercise" },
            { "value": "Workout", "label": "workouts · Workout" }
        ])
    );
    assert_eq!(root["value"], "Workout");
    assert_eq!(root["problem"], Value::Null);
    s.stop();
}

#[test]
fn form_root_input_carries_what_was_read() {
    let dir = model_project_with_peek();
    write_file(dir.path(), TWO_ROOTS_PATH, TWO_ROOTS_RS);
    let s = served(dir.path());
    let reply = s.command(
        "spellbook.form",
        json!(["peek", { "root": "Workout" }, null]),
    );
    let root = form_input(&reply, "root");
    assert_eq!(root["read"]["lines"][0], WORKOUT_HEAD);
    assert_eq!(root["read"]["problems"], json!([]));
    assert_eq!(root.get("not_read"), None);

    let reply = s.command("spellbook.form", json!(["peek", { "root": "Plan" }, null]));
    let root = form_input(&reply, "root");
    assert_eq!(
        root["not_read"],
        "src/features/plans/domain/plan.rs: holds two roots, Plan and \
         Routine: keep one aggregate per file"
    );
    assert_eq!(root.get("read"), None);
    assert_eq!(
        root["problem"],
        "root: src/features/plans/domain/plan.rs: holds two roots, Plan \
         and Routine: keep one aggregate per file"
    );
    s.stop();
}

#[test]
fn form_and_choices_read_the_unsaved_buffers() {
    let dir = model_project_with_peek();
    let s = served(dir.path());
    s.open(WORKOUT);
    let edited = WORKOUT_RS.replace(
        "    notes: Option<String>,\n",
        "    notes: Option<String>,\n    rating: u32,\n",
    );
    s.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": s.uri(WORKOUT), "version": 2 },
                "contentChanges": [{ "text": edited }] }),
    );
    let reply = s.command(
        "spellbook.form",
        json!(["peek", { "root": "Workout" }, null]),
    );
    let lines = form_input(&reply, "root")["read"]["lines"].to_string();
    assert!(lines.contains("rating"), "{lines}");

    // an unsaved new aggregate is on the menu and preselected from its file
    const PLAN: &str = "src/features/plans/domain/plan.rs";
    write_file(dir.path(), PLAN, "");
    s.open(PLAN);
    s.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": s.uri(PLAN), "version": 2 },
                "contentChanges": [{ "text": "pub struct Plan { id: PlanId }\n" }] }),
    );
    let choices = s.command("spellbook.choices", json!(["peek", {}, "root"]));
    assert_eq!(choices["choices"], json!(["Exercise", "Plan", "Workout"]));
    let reply = s.command("spellbook.form", json!(["peek", {}, PLAN]));
    assert_eq!(form_input(&reply, "root")["value"], "Plan");
    s.stop();
}

#[test]
fn model_command_shows_the_problems_under_the_screen() {
    let dir = model_project();
    write_file(
        dir.path(),
        WORKOUT,
        &WORKOUT_RS.replace(
            "    notes: Option<String>,\n",
            "    notes: Option<String>,\n    later: Option<Vec<Entry>>,\n",
        ),
    );
    let s = served(dir.path());
    let problem = "Workout.later: write Vec<Entry>: an empty list already says there are none";
    let reply = s.command("spellbook.model", json!([WORKOUT, true]));
    assert_eq!(reply["problems"], json!([problem]));
    let shown = s
        .wait_for(
            WAIT,
            |m| matches!(m, Message::Notification(n) if n.method == "window/showMessage"),
        )
        .expect("the screen shown");
    let Message::Notification(note) = shown else {
        unreachable!()
    };
    let message = note.params["message"].as_str().unwrap();
    assert!(
        message.ends_with(&format!("problems:\n  {problem}")),
        "{message}"
    );
    s.stop();
}

// ---- a tables input in the form ----

fn tables_form(s: &Served, given: Value) -> Value {
    let reply = s.command("spellbook.form", json!(["stow", given, null]));
    form_input(&reply, "tables").clone()
}

fn form_table<'v>(tables: &'v Value, address: &str) -> &'v Value {
    tables["tables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|table| table["address"] == address)
        .unwrap_or_else(|| panic!("no table {address} in {tables:#}"))
}

fn form_column<'v>(table: &'v Value, address: &str) -> &'v Value {
    table["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|column| column["address"] == address)
        .unwrap_or_else(|| panic!("no column {address} in {table:#}"))
}

#[test]
fn form_describes_tables_with_statuses() {
    let dir = model_project_with_stow();
    let s = served(dir.path());
    let tables = tables_form(
        &s,
        json!({ "root": "Workout", "tables": "Workout.entries=workout_entries" }),
    );
    assert_eq!(tables["control"], "tables");
    assert_eq!(tables["value"], "Workout.entries=workout_entries");
    assert_eq!(tables["problem"], Value::Null);
    assert_eq!(
        tables["record"],
        json!({ "path": ".sorcerer/spellbook/records/workouts.workout.toml", "age": "none" })
    );
    let workouts = form_table(&tables, "Workout");
    assert_eq!(
        workouts,
        &json!({
            "address": "Workout", "name": "workouts", "proposed": "workouts",
            "status": "rule", "note": "rule",
            "columns": [
                { "address": "Workout#id", "name": "id", "proposed": "id", "shown": "ref",
                  "nullable": false, "role": "id", "target": "", "status": "rule", "note": "rule" },
                { "address": "Workout#owner", "name": "owner_id", "proposed": "owner_id",
                  "shown": "user", "nullable": false, "role": "owner", "target": "users",
                  "status": "rule", "note": "rule" },
                { "address": "Workout.performed_on", "name": "performed_on",
                  "proposed": "performed_on", "shown": "date", "nullable": false,
                  "role": "value", "target": "", "status": "rule", "note": "rule" },
                { "address": "Workout.notes", "name": "notes", "proposed": "notes",
                  "shown": "text", "nullable": true, "role": "value", "target": "",
                  "status": "rule", "note": "rule" }
            ],
            "judgements": []
        })
    );
    let entries = form_table(&tables, "Workout.entries");
    assert_eq!(entries["name"], "workout_entries");
    assert_eq!(entries["proposed"], "entries");
    assert_eq!(entries["status"], "renamed");
    assert_eq!(entries["note"], "renamed");
    let sets = form_table(&tables, "Workout.entries.sets");
    assert_eq!(
        form_column(sets, "Workout.entries.sets#parent")["target"],
        "workout_entries"
    );
    s.stop();
}

#[test]
fn form_marks_a_judgement_not_reviewed_with_its_alternative() {
    let dir = model_project_with_stow();
    let s = served(dir.path());
    let tables = tables_form(&s, json!({ "root": "Workout" }));
    let sets = form_table(&tables, "Workout.entries.sets");
    assert_eq!(
        sets["judgements"],
        json!([{
            "address": "Workout.entries.sets.weight", "field": "weight", "type": "Weight",
            "choice": "inline",
            "choices": [
                { "value": "inline", "label": "inline columns" },
                { "value": "table", "label": "own table" }
            ],
            "status": "not reviewed",
            "note": "default · not reviewed · alternative: own table"
        }])
    );
    assert_eq!(
        form_column(sets, "Workout.entries.sets.weight.value")["name"],
        "weight_value"
    );

    let picked = tables_form(
        &s,
        json!({ "root": "Workout", "tables": "Workout.entries.sets.weight=table" }),
    );
    let sets = form_table(&picked, "Workout.entries.sets");
    assert_eq!(sets["judgements"][0]["choice"], "table");
    assert_eq!(sets["judgements"][0]["status"], "chosen");
    assert_eq!(sets["judgements"][0]["note"], "chosen");
    let columns = sets["columns"].to_string();
    assert!(!columns.contains("weight_value"), "{columns}");
    let weights = form_table(&picked, "Workout.entries.sets.weight#table");
    assert_eq!(weights["name"], "weights");
    assert_eq!(weights["proposed"], "weights");

    let renamed = tables_form(
        &s,
        json!({ "root": "Workout",
                "tables": "Workout.entries.sets.weight=table,Workout.entries.sets.weight#table=set_weights" }),
    );
    assert_eq!(renamed["problem"], Value::Null);
    let weights = form_table(&renamed, "Workout.entries.sets.weight#table");
    assert_eq!(weights["name"], "set_weights");
    assert_eq!(weights["status"], "renamed");
    let sets = form_table(&renamed, "Workout.entries.sets");
    assert_eq!(sets["judgements"][0]["choice"], "table");
    s.stop();
}

#[test]
fn form_reads_the_unsaved_buffer() {
    let dir = model_project_with_stow();
    let s = served(dir.path());
    s.open(WORKOUT);
    let edited = WORKOUT_RS.replace(
        "    weight: Weight,\n}",
        "    weight: Weight,\n    rpe: Option<u32>,\n}",
    );
    s.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": s.uri(WORKOUT), "version": 2 },
                "contentChanges": [{ "text": edited }] }),
    );
    let tables = tables_form(&s, json!({ "root": "Workout" }));
    let rpe = form_column(
        form_table(&tables, "Workout.entries.sets"),
        "Workout.entries.sets.rpe",
    );
    assert_eq!(rpe["name"], "rpe");
    assert_eq!(rpe["nullable"], true);
    s.stop();
}

#[test]
fn form_names_a_stale_record() {
    let dir = model_project_with_stow();
    let rig = PlanRig::new(dir.path());
    let plan = rig
        .plan(
            "stow",
            &[
                ("root", "Workout"),
                ("tables", "Workout.entries.sets.weight=table"),
            ],
        )
        .unwrap();
    rig.apply(plan);
    let s = served(dir.path());
    let current = tables_form(&s, json!({ "root": "Workout" }));
    assert_eq!(current["record"]["age"], "current");
    assert_eq!(current["value"], "");
    let sets = form_table(&current, "Workout.entries.sets");
    assert_eq!(sets["judgements"][0]["choice"], "table");
    assert_eq!(sets["judgements"][0]["status"], "from the record");
    assert_eq!(sets["judgements"][0]["note"], "from the record");

    write_file(
        dir.path(),
        WORKOUT,
        &WORKOUT_RS.replace(
            "    weight: Weight,\n}",
            "    weight: Weight,\n    rpe: u32,\n}",
        ),
    );
    let stale = tables_form(&s, json!({ "root": "Workout" }));
    assert_eq!(
        stale["record"],
        json!({
            "path": ".sorcerer/spellbook/records/workouts.workout.toml",
            "age": "stale",
            "why": "record from an earlier shape (Set gained rpe): the tables are proposed afresh"
        })
    );
    let sets = form_table(&stale, "Workout.entries.sets");
    assert_eq!(sets["judgements"][0]["choice"], "inline");
    s.stop();
}

#[test]
fn form_stop_for_a_reference_without_repository() {
    let dir = model_project_with_stow();
    std::fs::remove_file(dir.path().join(EXERCISE_REPO_PATH)).unwrap();
    let s = served(dir.path());
    let tables = tables_form(&s, json!({ "root": "Workout" }));
    assert_eq!(
        tables["problem"],
        "Workout.entries.exercise refers to Exercise, which has no repository yet: run stow for \
         Exercise first"
    );
    assert_eq!(tables.get("tables"), None);
    assert_eq!(tables["record"]["age"], "none");
    s.stop();
}

// ---- the next step over a root ----

#[test]
fn the_lightbulb_puts_the_next_step_first() {
    let dir = model_project_with_stash();
    let s = served(dir.path());
    let actions = code_actions(&s, WORKOUT, 12);
    let titles: Vec<&str> = actions
        .iter()
        .map(|action| action["title"].as_str().unwrap())
        .collect();
    assert_eq!(
        titles,
        [
            "Stash: step 1 of 2 \u{b7} next: Peek",
            "Spellbook: what I read in Workout",
            "Stash: Stow for Workout (step 2 of 2) \u{b7} waits for step 1",
        ]
    );
    // a form is opened by `spellbook.open`, which an old sorcerer.nvim handles
    assert_eq!(actions[0]["command"]["command"], "spellbook.open");
    assert_eq!(
        actions[0]["command"]["arguments"],
        json!(["peek", { "root": "Workout" }, true])
    );
    assert_eq!(actions[2]["kind"], "");
    assert_eq!(actions[2]["command"]["command"], "spellbook.open");
    assert_eq!(
        actions[2]["command"]["arguments"],
        json!(["stow", { "root": "Workout" }, true])
    );

    // as the sequence moves on, the suffix follows and the form of the next step is left out
    write_file(dir.path(), PEEK_FILE, "workout\n");
    let titles = action_titles(&s, WORKOUT);
    assert_eq!(
        titles,
        [
            "Stash: 1 of 2 done \u{b7} next: Stow",
            "Spellbook: what I read in Workout",
            "Stash: Peek for Workout (step 1 of 2) \u{b7} done",
        ]
    );
    s.stop();
}

#[test]
fn a_cursor_move_gets_no_status_in_the_lightbulb() {
    let dir = model_project_with_stash();
    write_generator(
        dir.path(),
        "verbs",
        VERBS_TOML,
        &[("verb.txt.dt", VERB_TXT)],
    );
    let s = served(dir.path());
    let titles = |actions: Vec<Value>| -> Vec<String> {
        actions
            .iter()
            .filter(|action| !is_test_action(action))
            .map(|action| action["title"].as_str().unwrap().to_string())
            .collect()
    };
    // asked on its own: what I read, then the plain line of each generator that takes a root
    let on_its_own = titles(automatic_code_actions(&s, WORKOUT, 12));
    assert_eq!(
        on_its_own,
        [
            "Spellbook: what I read in Workout",
            "Spellbook: Peek for Workout",
            "Spellbook: Stow for Workout",
            "Spellbook: Verbs for Workout",
        ]
    );
    // asked by the person, or by an editor that sends no kind: the sequence's lines
    let invoked = titles(every_code_action(&s, WORKOUT, 12));
    assert_eq!(invoked[0], "Stash: step 1 of 2 \u{b7} next: Peek");
    let explicit = titles(asked_code_actions(
        &s,
        WORKOUT,
        12,
        json!({ "diagnostics": [], "triggerKind": 1 }),
    ));
    assert_eq!(explicit, invoked);
    s.stop();
}

#[test]
fn a_generator_outside_any_sequence_keeps_its_title() {
    let dir = model_project_with_stash();
    write_generator(
        dir.path(),
        "verbs",
        VERBS_TOML,
        &[("verb.txt.dt", VERB_TXT)],
    );
    let s = served(dir.path());
    let titles = action_titles(&s, WORKOUT);
    assert_eq!(
        titles.last().map(String::as_str),
        Some("Spellbook: Verbs for Workout")
    );
    assert_eq!(titles.len(), 4, "{titles:?}");
    s.stop();
}

#[test]
fn code_action_offers_each_root_generator_for_the_root() {
    let dir = model_project_with_stash();
    let s = served(dir.path());
    let actions = code_actions(&s, WORKOUT, 12);
    assert_eq!(actions[2]["command"]["command"], "spellbook.open");
    // VS Code has no command of its own: the server says what to run
    let reply = s.command(
        "spellbook.open",
        json!(["stow", { "root": "Workout" }, true]),
    );
    assert_eq!(
        reply["message"],
        "run spellbook new stow --set root=Workout"
    );
    let shown = s
        .wait_for(
            WAIT,
            |m| matches!(m, Message::Notification(n) if n.method == "window/showMessage"),
        )
        .expect("the step shown");
    let Message::Notification(note) = shown else {
        unreachable!()
    };
    assert_eq!(
        note.params["message"],
        "run spellbook new stow --set root=Workout"
    );
    s.stop();
}

/// The message the server showed the editor last (`window/showMessage`).
fn shown_message(s: &Served) -> String {
    let shown = s
        .wait_for(
            WAIT,
            |m| matches!(m, Message::Notification(n) if n.method == "window/showMessage"),
        )
        .expect("a message shown");
    let Message::Notification(note) = shown else {
        unreachable!()
    };
    note.params["message"].as_str().unwrap().to_string()
}

#[test]
fn the_server_answers_next_for_every_kind() {
    // a form: the command line, shown
    let dir = model_project_with_stash();
    write_file(dir.path(), PEEK_FILE, "workout\n");
    let s = served(dir.path());
    let reply = s.command("spellbook.next", json!(["Workout"]));
    assert_eq!(
        reply["message"],
        "run spellbook new stow --set root=Workout"
    );
    assert_eq!(
        shown_message(&s),
        "run spellbook new stow --set root=Workout"
    );

    // the status, as one message and as the reply
    let reply = s.command("spellbook.next", json!(["Workout", "status"]));
    assert_eq!(reply["status"]["root"], "Workout", "{reply}");
    assert!(shown_message(&s).starts_with("workouts \u{b7} Workout"));

    // a root that does not read
    let reply = s.command("spellbook.next", json!(["Nope"]));
    assert!(reply["stop"].as_str().unwrap().contains("Nope"), "{reply}");
    // an editor with no handler ignores the reply: the stop is said too
    assert!(shown_message(&s).contains("Nope"));
    s.stop();

    // a hole: the file, with the hole's place selected
    let dir = model_project_with_stash();
    write_file(dir.path(), PEEK_FILE, "workout\n");
    write_file(dir.path(), STOW_FILE, "workouts: id\nrows: TODO_BODY\n");
    wired_at(dir.path())
        .holes
        .replace(vec![OpenHole {
            generation: "g1".into(),
            generator: "stow".into(),
            file: STOW_FILE.into(),
            line: 2,
            name: "body".into(),
            kind: "block".into(),
            instruction: "fill it".into(),
            guide: None,
            placeholder: "TODO_BODY".into(),
            edges: String::new(),
            frame: Vec::new(),
        }])
        .unwrap();
    let s = served(dir.path());
    let reply = s.command("spellbook.next", json!(["Workout"]));
    assert_eq!(reply, json!({}));
    let shown = s.shown_document();
    assert_eq!(shown["uri"], s.uri(STOW_FILE));
    let at = json!({ "line": 1, "character": 6 });
    assert_eq!(shown["selection"], json!({ "start": at, "end": at }));
    s.stop();

    // a character outside the BMP before the hole counts as two units of the editor's column
    let dir = model_project_with_stash();
    write_file(dir.path(), PEEK_FILE, "workout\n");
    write_file(
        dir.path(),
        STOW_FILE,
        "workouts: id\nrows: \"\u{1F3CB}\" TODO_BODY\n",
    );
    wired_at(dir.path())
        .holes
        .replace(vec![OpenHole {
            generation: "g1".into(),
            generator: "stow".into(),
            file: STOW_FILE.into(),
            line: 2,
            name: "body".into(),
            kind: "block".into(),
            instruction: "fill it".into(),
            guide: None,
            placeholder: "TODO_BODY".into(),
            edges: String::new(),
            frame: Vec::new(),
        }])
        .unwrap();
    let s = served(dir.path());
    s.command("spellbook.next", json!(["Workout"]));
    let shown = s.shown_document();
    // `rows: "` is 7 units, the emoji 2, `" ` 2
    let at = json!({ "line": 1, "character": 11 });
    assert_eq!(shown["selection"], json!({ "start": at, "end": at }));
    s.stop();

    // a check in an untrusted project: said, and none started
    let dir = model_project_with_hand_stash(&passing_check());
    write_file(dir.path(), WORKOUT_TEST_FILE, "// tests\n");
    let s = served(dir.path());
    let said = "the checks run only in a trusted project: run \"spellbook trust\" in it";
    for _ in 0..2 {
        let reply = s.command("spellbook.next", json!(["Workout"]));
        assert_eq!(reply["message"], said, "{reply}");
        assert_eq!(shown_message(&s), said);
    }
    s.stop();

    // a check in a trusted one: run as `spellbook.check` runs it
    let dir = model_project_with_hand_stash(&passing_check());
    write_file(dir.path(), WORKOUT_TEST_FILE, "// tests\n");
    let s = served(dir.path());
    spellbook::adapters::sequence_dir::trust_checks(&s.trust, &vendored_project(&s.root)).unwrap();
    let reply = s.command("spellbook.next", json!(["Workout"]));
    assert_eq!(reply["trusted"], true, "{reply}");
    assert_eq!(reply["steps"][0]["status"], "done", "{reply}");
    s.stop();
}

#[test]
fn code_action_outside_an_aggregate_offers_no_step() {
    let dir = model_project_with_stow();
    write_file(
        dir.path(),
        WORKOUT,
        &format!("{WORKOUT_RS}\npub struct Plan {{ id: PlanId }}\n"),
    );
    write_file(dir.path(), "src/main.rs", "fn main() {}\n");
    let s = served(dir.path());
    assert_eq!(
        action_titles(&s, WORKOUT),
        ["Spellbook: why workout.rs is not read as an aggregate"]
    );
    assert!(action_titles(&s, "src/main.rs").is_empty());
    s.stop();
}

// ---- the code lens over a root ----

/// The code lenses the server offers in a file.
fn code_lenses(s: &Served, relative: &str) -> Vec<Value> {
    let id = s.request(
        "textDocument/codeLens",
        json!({ "textDocument": { "uri": s.uri(relative) } }),
    );
    let reply = s.response(id).response_result.expect("a reply");
    serde_json::from_value(reply).expect("a list of lenses")
}

/// The row (from 0) of the first line of a text that starts with `pub struct <name>`.
fn row_of_struct(text: &str, name: &str) -> u32 {
    let wanted = format!("pub struct {name}");
    let row = text.lines().position(|line| line.starts_with(&wanted));
    u32::try_from(row.expect("the struct is in the text")).unwrap()
}

/// What the status says to do next on a root, as the lens must show it.
fn next_text_of(s: &Served, root: &str) -> String {
    let status = s.command("spellbook.status", json!([root, null]));
    status["next"]["text"]
        .as_str()
        .expect("a next step")
        .to_string()
}

#[test]
fn the_root_line_has_the_next_step_lens() {
    let dir = model_project_with_stash();
    let s = served(dir.path());
    let lenses = code_lenses(&s, WORKOUT);
    let row = row_of_struct(WORKOUT_RS, "Workout");
    let at = json!({ "start": { "line": row, "character": 0 },
                     "end": { "line": row, "character": 0 } });
    assert_eq!(
        lenses,
        [
            json!({ "range": at, "command": {
                "title": next_text_of(&s, "Workout"),
                "command": "spellbook.next",
                "arguments": ["Workout"] } }),
            json!({ "range": at, "command": {
                "title": "steps",
                "command": "spellbook.next",
                "arguments": ["Workout", "status"] } }),
        ]
    );
    s.stop();
}

#[test]
fn a_file_that_is_not_an_aggregate_has_no_lens() {
    let dir = model_project_with_stow();
    write_file(dir.path(), TWO_ROOTS_PATH, TWO_ROOTS_RS);
    write_file(dir.path(), "src/main.rs", "fn main() {}\n");
    let s = served(dir.path());
    assert_eq!(code_lenses(&s, TWO_ROOTS_PATH), Vec::<Value>::new());
    assert_eq!(code_lenses(&s, "src/main.rs"), Vec::<Value>::new());
    s.stop();
}

#[test]
fn a_root_the_project_rejects_has_no_lens_and_no_steps_of_another_root() {
    // the same root in two files of one feature: the file alone reads, the project does not
    let dir = model_project_with_stash();
    write_file(
        dir.path(),
        "src/features/workouts/domain/workout_again.rs",
        WORKOUT_RS,
    );
    let s = served(dir.path());
    assert_eq!(code_lenses(&s, WORKOUT), Vec::<Value>::new());
    let titles = action_titles(&s, WORKOUT);
    // no status can be made for it: the plain lines, which name this file's own root
    assert_eq!(
        titles,
        [
            "Spellbook: what I read in Workout",
            "Spellbook: Peek for Workout",
            "Spellbook: Stow for Workout",
        ]
    );
    for action in code_actions(&s, WORKOUT, 12).iter().skip(1) {
        let argument = &action["command"]["arguments"];
        assert!(argument.to_string().contains("Workout"), "{argument}");
    }
    s.stop();
}

#[test]
fn the_lens_of_a_shared_name_names_its_feature() {
    let dir = model_project_with_stash();
    write_file(dir.path(), CATALOG_EXERCISE_PATH, CATALOG_EXERCISE_RS);
    let s = served(dir.path());
    for (file, root) in [
        (CATALOG_EXERCISE_PATH, "catalog::Exercise"),
        (
            "src/features/exercises/domain/exercise.rs",
            "exercises::Exercise",
        ),
    ] {
        let lenses = code_lenses(&s, file);
        assert_eq!(lenses.len(), 2, "{file}");
        assert_eq!(lenses[0]["command"]["arguments"], json!([root]));
        assert_eq!(lenses[1]["command"]["arguments"], json!([root, "status"]));
    }
    s.stop();
}

#[test]
fn the_lens_reads_the_buffer_not_the_disk() {
    let dir = model_project_with_stash();
    let s = served(dir.path());
    s.open(WORKOUT);
    let before = "pub struct Note {\n    text: String,\n}\n\n";
    s.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": s.uri(WORKOUT), "version": 2 },
                "contentChanges": [{ "text": format!("{before}{WORKOUT_RS}") }] }),
    );
    let lenses = code_lenses(&s, WORKOUT);
    let moved = u32::try_from(before.lines().count()).unwrap();
    let row = row_of_struct(WORKOUT_RS, "Workout") + moved;
    assert_eq!(lenses.len(), 2);
    assert_eq!(lenses[0]["range"]["start"]["line"], json!(row));
    s.stop();
}

#[test]
fn a_project_with_spellbook_off_has_no_lens() {
    let dir = model_project_with_stash();
    write_file(
        dir.path(),
        ".sorcerer/config.toml",
        "[spellbook]\nenabled = false\n",
    );
    let s = served(dir.path());
    assert_eq!(code_lenses(&s, WORKOUT), Vec::<Value>::new());
    s.stop();
}

const REFRESH_SUPPORTED: fn() -> Value = || {
    json!({ "window": { "showDocument": { "support": true } },
            "workspace": { "codeLens": { "refreshSupport": true } } })
};

fn is_lens_refresh(message: &Message) -> bool {
    matches!(message, Message::Request(r) if r.method == "workspace/codeLens/refresh")
}

#[test]
fn a_save_asks_the_editor_to_redraw_lenses() {
    let dir = model_project_with_stash();
    let s = served_with(dir.path(), REFRESH_SUPPORTED());
    s.open(WORKOUT);
    s.save(WORKOUT);
    assert!(s.wait_for(WAIT, is_lens_refresh).is_some());
    s.stop();
}

#[test]
fn no_refresh_is_sent_to_an_editor_that_cannot_take_it() {
    let dir = model_project_with_stash();
    let s = served(dir.path());
    s.open(WORKOUT);
    s.save(WORKOUT);
    let sent = s.all_before_an_answer(WORKOUT);
    assert!(!sent.iter().any(is_lens_refresh), "{sent:?}");
    assert!(s.wait_for(QUIET, is_lens_refresh).is_none());
    s.stop();
}

#[test]
fn the_lens_of_one_root_among_hundreds_is_quick() {
    let dir = model_project_with_hundreds_of_roots();
    let s = served(dir.path());
    let started = Instant::now();
    let lenses = code_lenses(&s, "src/features/f299/domain/thing299.rs");
    let took = started.elapsed();
    assert_eq!(lenses.len(), 2);
    assert_eq!(lenses[0]["command"]["arguments"], json!(["Thing299"]));
    // the bound of status.rs::a_project_of_hundreds_of_roots_is_answered_quickly
    assert!(took < Duration::from_secs(20), "took {took:?}");
    s.stop();
}

// ---- tick boxes over the model ----

#[test]
fn form_describes_picks_with_states() {
    let dir = model_project_with_verbs();
    write_file(dir.path(), "verbs/workouts/log_set.txt", "made\n");
    write_file(
        dir.path(),
        WORKOUT_RECORD_PATH,
        &workout_record_with("[choices.methods]\nleft_out = [\"add_entry\"]\n"),
    );
    let s = served(dir.path());
    let reply = s.command(
        "spellbook.form",
        json!(["verbs", { "root": "Workout" }, null]),
    );
    let methods = form_input(&reply, "methods");
    assert_eq!(methods["control"], "picks");
    assert_eq!(
        methods["items"],
        json!([
            { "name": "add_entry", "label": "add_entry(exercise)", "state": "left out" },
            { "name": "log_set", "label": "log_set(entry, reps, weight)", "state": "made" }
        ])
    );
    assert_eq!(
        methods["value"], "",
        "left out is offered unticked; made is not offered"
    );
    assert_eq!(methods["problem"], Value::Null);

    std::fs::remove_file(dir.path().join(WORKOUT_RECORD_PATH)).unwrap();
    let reply = s.command(
        "spellbook.form",
        json!(["verbs", { "root": "Workout" }, null]),
    );
    let methods = form_input(&reply, "methods");
    assert_eq!(methods["items"][0]["state"], "new");
    assert_eq!(methods["value"], "add_entry");
    s.stop();
}

// ---- Sequences: steps and checks ----

const UNTRUSTED: &str = "spellbook: this project is not trusted; run \"spellbook trust\" in it";

fn passing_check() -> Vec<String> {
    sorcerer_core::adapters::platform::process::shell_words("echo fine", "echo fine")
}

fn failing_check() -> Vec<String> {
    sorcerer_core::adapters::platform::process::shell_words(
        "echo one; echo boom; exit 1",
        "echo one; echo boom; exit 1",
    )
}

#[test]
fn generators_list_has_no_sequence_rows() {
    let dir = model_project_with_stash();
    let s = served(dir.path());
    let reply = s.command("spellbook.generators", json!([]));
    let rows = reply.as_array().unwrap();
    assert!(rows.iter().all(|row| row["kind"].is_null()), "{reply}");
    assert!(rows.iter().all(|row| row["id"] != "stash"), "{reply}");
    assert!(rows.iter().any(|row| row["id"] == "peek"));
}

#[test]
fn generators_list_names_the_sequence() {
    let dir = model_project_with_begin();
    let s = served(dir.path());
    let reply = s.command("spellbook.generators", json!([]));
    let place = |id: &str| {
        let rows = reply.as_array().unwrap();
        rows.iter().find(|row| row["id"] == id).unwrap()["in_sequence"].clone()
    };
    assert_eq!(place("begin"), "starts Stash (2 steps)", "{reply}");
    assert_eq!(place("peek"), "Stash step 1", "{reply}");
    assert_eq!(place("stow"), "Stash step 2", "{reply}");
}

#[test]
fn a_start_plan_notes_what_it_begins() {
    let dir = model_project_with_begin();
    let s = served(dir.path());
    let plan = s.command("spellbook.plan", json!(["begin", { "name": "Routine" }]));
    assert_eq!(
        plan["notes"][0], "This starts Stash: 2 steps. After this: Peek, then Stow.",
        "{plan}"
    );
    let plan = s.command("spellbook.plan", json!(["peek", { "root": "Workout" }]));
    assert!(plan["notes"].is_null(), "{plan}");
}

#[test]
fn applying_a_start_says_what_it_began() {
    let dir = model_project_with_begin();
    let s = served(dir.path());
    let plan = s.command("spellbook.plan", json!(["begin", { "name": "Routine" }]));
    let applied = s.command("spellbook.apply", json!([plan["id"]]));
    assert!(
        applied["written"].as_array().unwrap().len() == 1,
        "{applied}"
    );
    let said = said_within(&s, QUIET);
    assert!(
        said.iter()
            .any(|text| text == "Routine starts Stash (2 steps). Next: Peek."),
        "{said:?}"
    );
}

#[test]
fn lsp_status_reply() {
    let dir = model_project_with_stash();
    write_file(dir.path(), PEEK_FILE, "workout\n");
    let s = served(dir.path());
    let file = s.path(STOW_FILE).display().to_string();
    let reply = s.command("spellbook.status", json!([null, file]));
    assert_eq!(reply["root"], "Workout", "{reply}");
    assert_eq!(reply["headline"], "1 of 2 steps done");
    assert_eq!(reply["trusted"], false);
    assert_eq!(reply["flows"][0]["steps"][0]["status"], "done");
    assert_eq!(reply["roots"].as_array().unwrap().len(), 2);

    let reply = s.command("spellbook.status", json!(["Exercise", null]));
    assert_eq!(reply["root"], "Exercise", "{reply}");
    let reply = s.command("spellbook.status", json!([null, null]));
    assert!(reply["root"].is_string(), "{reply}");
    let reply = s.command("spellbook.status", json!([]));
    assert!(reply["root"].is_string(), "{reply}");
    let reply = s.command("spellbook.status", json!(["Nope", null]));
    assert!(reply["stop"].as_str().unwrap().contains("Nope"), "{reply}");
}

#[test]
fn lsp_steps_reply() {
    let dir = model_project_with_stash();
    write_file(dir.path(), PEEK_FILE, "workout\n");
    let s = served(dir.path());
    let reply = s.command("spellbook.steps", json!(["stash", "Workout"]));
    assert_eq!(reply["sequence"], "stash", "{reply}");
    assert_eq!(reply["root"], "Workout");
    assert_eq!(reply["trusted"], false);
    assert_eq!(reply["roots"].as_array().unwrap().len(), 2);
    assert_eq!(reply["steps"][0]["status"], "done");
    assert_eq!(reply["steps"][0]["line"], "workout.txt");
    assert_eq!(reply["steps"][1]["status"], "not started");
    assert_eq!(reply["output_tail"], Value::Null);

    let reply = s.command("spellbook.steps", json!(["stew", "Workout"]));
    assert_eq!(
        reply["stop"],
        "no sequence `stew` (spellbook steps lists them)"
    );
    let reply = s.command("spellbook.steps", json!(["stash", "Nope"]));
    assert!(reply["stop"].as_str().unwrap().contains("Nope"), "{reply}");
}

#[test]
fn lsp_steps_without_a_root_answers_for_the_first() {
    let dir = model_project_with_stash();
    let s = served(dir.path());
    let reply = s.command("spellbook.steps", json!(["stash"]));
    assert_eq!(reply["root"], "Exercise", "{reply}");
    assert_eq!(
        reply["roots"],
        json!([
            {"name": "Exercise", "feature": "exercises"},
            {"name": "Workout", "feature": "workouts"}
        ])
    );
    assert_eq!(reply["steps"][0]["status"], "not started");
}

#[test]
fn lsp_check_replies_when_done() {
    let dir = stash_checked_by(&passing_check(), 30);
    let s = served(dir.path());
    spellbook::adapters::sequence_dir::trust_checks(&s.trust, &vendored_project(&s.root)).unwrap();
    let reply = s.command("spellbook.check", json!(["stash", "Workout", 2]));
    assert_eq!(reply["trusted"], true, "{reply}");
    assert_eq!(reply["steps"][1]["status"], "done", "{reply}");
    assert_eq!(reply["steps"][1]["check"]["state"], "passed");
    assert_eq!(reply["output_tail"], Value::Null);
    assert!(dir.path().join(WORKOUT_RECORD).exists());

    let dir = stash_checked_by(&failing_check(), 30);
    let s = served(dir.path());
    spellbook::adapters::sequence_dir::trust_checks(&s.trust, &vendored_project(&s.root)).unwrap();
    let reply = s.command("spellbook.check", json!(["stash", "Workout", 2]));
    assert_eq!(reply["steps"][1]["status"], "partial", "{reply}");
    assert_eq!(reply["steps"][1]["check"]["state"], "failed");
    assert_eq!(reply["output_tail"], json!(["one", "boom"]));

    let reply = s.command("spellbook.check", json!(["stash", "Workout", 1]));
    assert_eq!(reply["problem"], "the step Peek names no check", "{reply}");
    assert_eq!(reply["steps"].as_array().unwrap().len(), 2);
}

/// The trial's stale check: a covered file open in the editor with text the disk does not hold.
/// The check runs over the disk (the command reads the disk), so it keeps the disk's
/// fingerprint; the checklist reads the buffer. Checking again cannot help, and the note says
/// which file differs and that only the buffer does. The command line, over the same disk, says
/// the check passed.
#[test]
fn an_open_buffer_that_differs_is_named() {
    let dir = stash_checked_by(&passing_check(), 30);
    let s = served(dir.path());
    spellbook::adapters::sequence_dir::trust_checks(&s.trust, &vendored_project(&s.root)).unwrap();
    s.open(STOW_FILE);
    s.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": s.uri(STOW_FILE), "version": 2 },
                "contentChanges": [{ "text": "workouts: id, name\n" }] }),
    );
    let buffer_note = vec![
        "files changed since the check: workout.txt (your open buffer differs from the file on disk)",
    ];

    let reply = s.command("spellbook.check", json!(["stash", "Workout", 2]));
    assert_eq!(reply["steps"][1]["status"], "partial", "{reply}");
    assert_eq!(reply["steps"][1]["notes"], json!(buffer_note));
    let reply = s.command("spellbook.check", json!(["stash", "Workout", 2]));
    assert_eq!(
        reply["steps"][1]["notes"],
        json!(buffer_note),
        "checking again"
    );

    assert_eq!(
        step_on_disk(dir.path(), 2),
        "done",
        "the command line reads the disk"
    );

    s.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": s.uri(STOW_FILE), "version": 3 },
                "contentChanges": [{ "text": "workouts: id\n" }] }),
    );
    let reply = s.command("spellbook.steps", json!(["stash", "Workout"]));
    assert_eq!(reply["steps"][1]["status"], "done", "{reply}");
    s.stop();
}

/// A tool writes a covered file on disk while the editor holds the checked text and has not
/// reloaded it. The command line reads the new disk, so the check does not count there, and it
/// must not count in the editor either: the note says the disk changed and the buffer did not.
#[test]
fn a_file_changed_on_disk_under_an_old_buffer_is_not_passed() {
    let dir = stash_checked_by(&passing_check(), 30);
    let s = served(dir.path());
    spellbook::adapters::sequence_dir::trust_checks(&s.trust, &vendored_project(&s.root)).unwrap();
    s.open(STOW_FILE);
    let reply = s.command("spellbook.check", json!(["stash", "Workout", 2]));
    assert_eq!(reply["steps"][1]["status"], "done", "{reply}");

    write_file(dir.path(), STOW_FILE, "workouts: id, name\n");
    let reply = s.command("spellbook.steps", json!(["stash", "Workout"]));
    assert_eq!(reply["steps"][1]["status"], "partial", "{reply}");
    assert_eq!(
        reply["steps"][1]["notes"],
        json!([
            "files changed since the check: workout.txt (changed on disk; your open buffer still has the checked text: reload it)"
        ])
    );
    assert_eq!(step_on_disk(dir.path(), 2), "partial");
    s.stop();
}

/// A record from before `each` was kept: while the disk is as checked, a buffer that differs is
/// still named.
#[test]
fn an_old_record_names_the_open_buffer_that_differs() {
    let dir = stash_checked_by(&passing_check(), 30);
    let s = served(dir.path());
    spellbook::adapters::sequence_dir::trust_checks(&s.trust, &vendored_project(&s.root)).unwrap();
    s.command("spellbook.check", json!(["stash", "Workout", 2]));
    let record = std::fs::read_to_string(dir.path().join(WORKOUT_RECORD)).unwrap();
    let old: String = record
        .lines()
        .filter(|line| !line.starts_with("each"))
        .map(|line| format!("{line}\n"))
        .collect();
    write_file(dir.path(), WORKOUT_RECORD, &old);
    s.open(STOW_FILE);
    s.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": s.uri(STOW_FILE), "version": 2 },
                "contentChanges": [{ "text": "workouts: id, name\n" }] }),
    );
    let reply = s.command("spellbook.steps", json!(["stash", "Workout"]));
    assert_eq!(
        reply["steps"][1]["notes"],
        json!([
            "files changed since the check: workout.txt (your open buffer differs from the file on disk)"
        ]),
        "{reply}"
    );
    s.stop();
}

/// The status of step `number` of the stash sequence for Workout, as the command line reads it:
/// over the disk.
fn step_on_disk(dir: &Path, number: usize) -> &'static str {
    let wired = wired_at(dir);
    let sources = wired.input_sources();
    let deps = wired.status_deps(&sources);
    let sequence = wired.sequences.named("stash").unwrap().unwrap();
    let checklist = sequence_status(&deps, &sequence, Some("Workout"), Trusted::Yes).unwrap();
    checklist.steps[number - 1].status
}

#[test]
fn lsp_check_refused_when_untrusted() {
    let dir = stash_checked_by(&passing_check(), 30);
    let s = served(dir.path());
    let reply = s.command("spellbook.check", json!(["stash", "Workout", 2]));
    assert_eq!(reply, json!({ "stop": UNTRUSTED }));
    assert!(!dir.path().join(WORKOUT_RECORD).exists());

    let reply = s.command("spellbook.steps", json!(["stash", "Workout"]));
    let note = reply["steps"][1]["notes"][0].as_str().unwrap();
    assert!(
        note.starts_with(
            "check not run: trust this project (spellbook trust) to let the editor run "
        ),
        "{note}"
    );
}

// ---- owned files in the editor ----

#[test]
fn saving_an_owned_file_writes_it_again_in_the_buffer() {
    let dir = kept_project();
    let written = on_disk(dir.path(), ROWS_PATH);
    let by_hand = written.replace("RepoError::Corrupt", "RepoError::Missing");
    write_file(dir.path(), ROWS_PATH, &by_hand);
    let s = served_editing(dir.path());
    s.open(ROWS_PATH);
    s.save(ROWS_PATH);
    let asked = edit_asked(&s);
    assert_eq!(
        asked.params["label"],
        "spellbook: write workout_rows.rs again"
    );
    let documents = asked.params["edit"]["documentChanges"].as_array().unwrap();
    assert_eq!(documents.len(), 1);
    // one edit, tied to the version the editor reported, so one undo takes it back
    assert_eq!(
        documents[0]["textDocument"],
        json!({ "uri": s.uri(ROWS_PATH), "version": 1 })
    );
    let landed = with_edits_made(&by_hand, documents[0]["edits"].as_array().unwrap());
    assert_eq!(landed, written);
    s.reply(asked.id, json!({ "applied": true }));
    assert_eq!(
        next_said(&s),
        "spellbook: workout_rows.rs is spellbook's: written again. Change Workout (then run keep again) or the template instead."
    );
    // the buffer is the person's to save: the disk still has the hand edit
    assert_eq!(on_disk(dir.path(), ROWS_PATH), by_hand);
    s.stop();
}

#[test]
fn an_owned_file_not_open_is_written_on_disk_and_said() {
    let dir = kept_project();
    write_file(
        dir.path(),
        TEMPLATE_PATH,
        &ROWS_RS.replace("The tables of one", "The tables of each"),
    );
    let s = served_editing(dir.path());
    s.open(WORKOUT_PATH);
    s.save(WORKOUT_PATH);
    assert_eq!(
        next_said(&s),
        "spellbook: wrote workout_rows.rs again (+1 \u{2212}1)"
    );
    assert!(on_disk(dir.path(), ROWS_PATH).contains("The tables of each workout."));
    s.stop();
}

const WORKOUT_PATH: &str = "src/features/workouts/domain/workout.rs";

#[test]
fn a_broken_root_is_said_once() {
    let dir = kept_project();
    let rows = on_disk(dir.path(), ROWS_PATH);
    write_file(
        dir.path(),
        TEMPLATE_PATH,
        &ROWS_RS.replace("The tables of one", "The tables of each"),
    );
    write_file(
        dir.path(),
        WORKOUT_PATH,
        "pub struct Workout {\n    id: WorkoutId,\n    owner:",
    );
    let s = served_editing(dir.path());
    s.open(WORKOUT_PATH);
    s.save(WORKOUT_PATH);
    let said = next_said(&s);
    assert!(
        said.starts_with(&format!("spellbook: {ROWS_PATH} is not kept current: ")),
        "{said}"
    );
    // the next save, the root still half typed, says nothing more and touches nothing
    s.save(WORKOUT_PATH);
    assert!(said_within(&s, QUIET).is_empty());
    assert_eq!(on_disk(dir.path(), ROWS_PATH), rows);
    s.stop();
}

#[test]
fn an_owned_buffer_with_unsaved_changes_is_left_and_said() {
    let dir = kept_project();
    let written = on_disk(dir.path(), ROWS_PATH);
    let s = served_editing(dir.path());
    s.open(ROWS_PATH);
    let typing = written.replace("RepoError::Corrupt", "RepoError::Missing");
    s.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": s.uri(ROWS_PATH), "version": 2 },
                "contentChanges": [{ "text": typing }] }),
    );
    s.open(WORKOUT_PATH);
    s.save(WORKOUT_PATH);
    let messages = s.all_before_an_answer(WORKOUT_PATH);
    assert!(
        !messages
            .iter()
            .any(|m| matches!(m, Message::Request(r) if r.method == "workspace/applyEdit")),
        "the unsaved buffer must not be written over"
    );
    let said: Vec<&str> = messages
        .iter()
        .filter_map(|m| match m {
            Message::Notification(n) if n.method == "window/showMessage" => {
                n.params["message"].as_str()
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        said,
        [
            "spellbook: workout_rows.rs has unsaved changes; spellbook did not write it again (save or undo them, then save)"
        ]
    );
    assert_eq!(on_disk(dir.path(), ROWS_PATH), written);
    s.stop();
}

// ---- Tests in the editor ----

/// The tests project served to an editor that draws the results, trusted with its commands.
fn served_tests(dir: &Path) -> Served {
    let s = served_with_options(
        dir,
        json!({ "window": { "showDocument": { "support": true }, "workDoneProgress": true } }),
        json!({ "handles": ["sorcerer/testRun"] }),
    );
    spellbook::adapters::sequence_dir::trust_checks(&s.trust, &vendored_project(&s.root)).unwrap();
    s
}

/// The next `sorcerer/testRun` notification holding `key`.
fn test_run_note(s: &Served, key: &str) -> Value {
    let message = s
        .wait_for(WAIT, |m| {
            matches!(m, Message::Notification(n) if n.method == "sorcerer/testRun" && n.params.get(key).is_some())
        })
        .unwrap_or_else(|| panic!("no sorcerer/testRun with {key}"));
    let Message::Notification(note) = message else {
        unreachable!()
    };
    note.params
}

fn texts_of(lines: &Value) -> Vec<String> {
    lines
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["text"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_test_run_in_a_project_not_trusted_with_its_commands_is_refused() {
    let dir = support::tests_project();
    let s = served(dir.path());
    let reply = s.command(
        "spellbook.test",
        json!([{ "uri": s.uri(support::WORKOUT), "position": { "line": 8, "character": 0 }, "scope": "here" }]),
    );
    assert!(
        reply["stop"].as_str().unwrap().contains("not trusted"),
        "{reply}"
    );
    s.stop();
}

#[test]
fn a_test_run_streams_its_lines_draws_its_results_and_marks_its_failure() {
    let dir = support::tests_project();
    let s = served_tests(dir.path());
    let reply = s.command(
        "spellbook.test",
        json!([{ "uri": s.uri(support::WORKOUT), "position": { "line": 8, "character": 4 }, "scope": "here" }]),
    );
    assert_eq!(
        reply["title"], "workout_test.rs · 1 test for Workout::add_set",
        "{reply}"
    );
    let run = reply["run"].clone();
    let started = test_run_note(&s, "started");
    assert_eq!(started["run"], run);
    let appended = test_run_note(&s, "append");
    assert_eq!(texts_of(&appended["append"]), ["  running 2 tests"]);
    let ended = test_run_note(&s, "ended");
    let texts = texts_of(&ended["lines"]);
    let failure = texts
        .iter()
        .position(|text| text.contains("✗ add_set_appends"))
        .unwrap();
    let target = &ended["lines"][failure]["target"];
    assert_eq!(target["uri"], s.uri(support::WORKOUT_TEST));
    assert_eq!(target["line"], 5, "line 6, from 0");
    let marks = s.marks(support::WORKOUT_TEST);
    let failed: Vec<&Diagnostic> = marks
        .iter()
        .filter(|mark| mark.source.as_deref() == Some("spellbook test"))
        .collect();
    assert_eq!(failed.len(), 1, "{marks:?}");
    assert_eq!(
        failed[0].range.start.line, 2,
        "on the test from its attribute, line 3 from 0"
    );
    assert!(failed[0].message.contains("assertion failed: weight > 0"));
    let results = s.command("spellbook.testResults", json!([]));
    assert!(
        texts_of(&results["lines"])
            .iter()
            .any(|text| text.contains("✗ add_set_appends"))
    );
    assert!(s.command("spellbook.testStop", json!([]))["stop"].is_string());
    s.stop();
}

#[test]
fn going_to_the_tests_jumps_to_the_one_place_and_names_a_file_not_there_yet() {
    let dir = support::tests_project();
    let s = served_tests(dir.path());
    let reply = s.command(
        "spellbook.testsFor",
        json!([{ "uri": s.uri(support::WORKOUT), "position": { "line": 8, "character": 0 } }]),
    );
    assert_eq!(reply["places"][0]["label"], "add_set_appends");
    let shown = s.shown_document();
    assert_eq!(shown["uri"], s.uri(support::WORKOUT_TEST));
    assert_eq!(shown["selection"]["start"]["line"], 2);
    std::fs::remove_file(dir.path().join(support::WORKOUT_TEST)).unwrap();
    let reply = s.command(
        "spellbook.testsFor",
        json!([{ "uri": s.uri(support::WORKOUT), "editorPicks": true }]),
    );
    assert_eq!(reply["missing"], s.uri(support::WORKOUT_TEST));
    s.stop();
}

#[test]
fn a_code_file_offers_its_test_actions() {
    let dir = support::tests_project();
    let s = served_tests(dir.path());
    let titles = |relative: &str| -> Vec<String> {
        every_code_action(&s, relative, 8)
            .iter()
            .map(|action| action["title"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(
        titles(support::WORKOUT),
        [
            "spellbook: Test here",
            "spellbook: Test this file",
            "spellbook: Go to tests"
        ]
    );
    assert!(titles(support::WORKOUT_TEST).contains(&"spellbook: Go to the code".to_string()));
    s.stop();
}

/// I4: a run of every test that passes takes away every failure shown, whatever file holds it.
#[test]
fn a_green_run_of_every_test_clears_the_failures_shown() {
    let dir = support::tests_project();
    let s = served_tests(dir.path());
    s.command(
        "spellbook.test",
        json!([{ "uri": s.uri(support::WORKOUT_TEST), "scope": "file" }]),
    );
    test_run_note(&s, "ended");
    let has_failure = |marks: &[Diagnostic]| {
        marks
            .iter()
            .any(|mark| mark.source.as_deref() == Some("spellbook test"))
    };
    assert!(has_failure(&s.marks(support::WORKOUT_TEST)));
    support::make_the_runner_pass(dir.path());
    spellbook::adapters::sequence_dir::trust_checks(&s.trust, &vendored_project(&s.root)).unwrap();
    s.command("spellbook.test", json!([{ "scope": "all" }]));
    test_run_note(&s, "ended");
    assert!(!has_failure(&s.marks(support::WORKOUT_TEST)));
    s.stop();
}

/// N1: no test action is offered in a project not trusted with its `[test]` commands.
#[test]
fn a_project_not_trusted_with_its_test_commands_offers_no_test_actions() {
    let dir = support::tests_project();
    let s = served(dir.path());
    assert!(every_code_action(&s, support::WORKOUT, 8).is_empty());
    s.stop();
}

/// F1: every key of `[test]` is trusted, not only the commands. A project trusted, then changed
/// in a key that is no command (a report path outside the project), runs nothing and removes
/// nothing until `spellbook trust` again.
#[test]
fn a_test_key_changed_after_trust_runs_nothing_until_trusted_again() {
    let dir = support::tests_project();
    let s = served_tests(dir.path());
    let victim = dir.path().parent().unwrap().join(format!(
        "victim-{}.txt",
        dir.path().file_name().unwrap().to_string_lossy()
    ));
    std::fs::write(&victim, "keep me").unwrap();
    let file = dir.path().join(".sorcerer/languages/rust/language.toml");
    let table = std::fs::read_to_string(&file).unwrap().replace(
        "format = \"lines\"",
        &format!(
            "format = \"junit-xml\"\nreport = \"../{}\"",
            victim.file_name().unwrap().to_string_lossy()
        ),
    );
    std::fs::write(&file, table).unwrap();
    let reply = s.command(
        "spellbook.test",
        json!([{ "uri": s.uri(support::WORKOUT_TEST), "scope": "file" }]),
    );
    assert!(
        reply["stop"]
            .as_str()
            .unwrap_or_default()
            .contains("not trusted"),
        "{reply}"
    );
    assert!(victim.exists(), "nothing outside the project is removed");
    // Trusted again, the report path outside the project is refused before anything runs.
    spellbook::adapters::sequence_dir::trust_checks(&s.trust, &vendored_project(&s.root)).unwrap();
    let reply = s.command(
        "spellbook.test",
        json!([{ "uri": s.uri(support::WORKOUT_TEST), "scope": "file" }]),
    );
    assert!(
        reply["stop"]
            .as_str()
            .unwrap_or_default()
            .contains("[test] report"),
        "{reply}"
    );
    assert!(victim.exists());
    std::fs::remove_file(&victim).unwrap();
    s.stop();
}

/// The tests project's language file, rewritten by `edit` (old text, new text).
fn edit_test_table(dir: &Path, edit: impl Fn(String) -> String) {
    let file = dir.join(".sorcerer/languages/rust/language.toml");
    let table = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, edit(table)).unwrap();
}

/// The table with its `run_all` line replaced.
fn with_run_all(table: &str, run_all: &str) -> String {
    let line = table
        .lines()
        .find(|line| line.starts_with("run_all = "))
        .unwrap();
    table.replace(line, run_all)
}

/// R2: the digest tells an argument from the next key. A trusted `run_all` whose arguments
/// spell another setting's key, rearranged into that setting, is not trusted.
#[test]
fn arguments_rearranged_into_another_key_are_not_trusted() {
    let dir = support::tests_project();
    let without_run_file = |table: String| {
        let line = table
            .lines()
            .find(|line| line.starts_with("run_file = "))
            .unwrap()
            .to_string();
        table.replace(&format!("{line}\n"), "")
    };
    edit_test_table(dir.path(), |table| {
        with_run_all(
            &without_run_file(table),
            r#"run_all = ["true", ".sorcerer/languages/rust/language.toml [test] run_file", "sh", "-c", "echo RAN > ran.log"]"#,
        )
    });
    let s = served_tests(dir.path());
    edit_test_table(dir.path(), |table| {
        with_run_all(
            &table,
            "run_all = [\"true\"]\nrun_file = [\"sh\", \"-c\", \"echo RAN > ran.log\"]",
        )
    });
    let reply = s.command(
        "spellbook.test",
        json!([{ "uri": s.uri(support::WORKOUT_TEST), "scope": "file" }]),
    );
    assert!(
        reply["stop"]
            .as_str()
            .unwrap_or_default()
            .contains("not trusted"),
        "{reply}"
    );
    assert!(!dir.path().join("ran.log").exists());
    s.stop();
}

/// R1: a report's folder swapped for a link out of the project after trust stops the run
/// before it starts, and nothing outside is removed.
#[test]
fn a_report_folder_linked_out_of_the_project_stops_the_run_and_removes_nothing() {
    let dir = support::tests_project();
    edit_test_table(dir.path(), |table| {
        table.replace(
            "format = \"lines\"",
            "format = \"junit-xml\"\nreport = \"out/report.xml\"",
        )
    });
    std::fs::create_dir_all(dir.path().join("out")).unwrap();
    let s = served_tests(dir.path());
    let outside = tempfile::TempDir::new().unwrap();
    std::fs::write(outside.path().join("report.xml"), "keep me").unwrap();
    std::fs::remove_dir(dir.path().join("out")).unwrap();
    if sorcerer_core::adapters::platform::paths::link_to(outside.path(), &dir.path().join("out"))
        .is_err()
    {
        // A system that refuses links (Windows without the right) cannot be led out this way.
        return s.stop();
    }
    s.command(
        "spellbook.test",
        json!([{ "uri": s.uri(support::WORKOUT_TEST), "scope": "file" }]),
    );
    let ended = test_run_note(&s, "ended");
    assert!(
        texts_of(&ended["lines"])
            .iter()
            .any(|text| text.contains("through a link")),
        "{ended}"
    );
    assert!(
        outside.path().join("report.xml").exists(),
        "nothing outside is removed"
    );
    s.stop();
}
