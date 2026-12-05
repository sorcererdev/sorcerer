//! A fake `claude -p --input-format stream-json --output-format stream-json` for the harness
//! tests. It writes its arguments and its first input line to files, reads a script, and plays
//! it: it really starts the MCP server named in `--mcp-config` and calls tools through it, and
//! really runs the hooks named in `--settings` after each tool call and at the end, logging
//! every result to a file of JSON lines.
//!
//! Like the real one, it stops playing its steps when a `PostToolUse` hook answers
//! `{"continue": false}`, and it runs a command it counts as read-only (`cat`, `grep`, `git`, …)
//! without asking the permission tool, unless the settings' `permissions.ask` names `Bash`.
//!
//! Its sessions behave as slice 0 measured the real one's (`lackey-claude-measure`): with
//! `--resume <id>` it keeps that session id; `total_cost_usd` is the whole session's total so
//! far (each run adds the script's `cost` to it), while `num_turns` counts this run only; a
//! session it never saw is refused, as a gone one is. Nothing the session holds grants a tool:
//! a medium that `--allowedTools` does not name is refused and listed in `permission_denials`,
//! as the real one refused a write on a resume that left the flag out.
//!
//! The script (`FAKE_LACKEY_SCRIPT`, JSON): `{"steps": [...], "cost": 0.71, "session":
//! "s1", "result": "done", "is_error": false, "hang": false}`, each step one of
//! `{"text": "…"}`, `{"tool": "write_file", "arguments": {…}}`, `{"builtin": "Read", "input":
//! {…}}`, `{"bash": "uv run pytest"}`, `{"sleep_ms": 100}`. The sessions are kept as files in
//! `FAKE_LACKEY_SESSIONS`, a directory (none kept without it). A `Read` step's hook input
//! carries its `tool_input` and a `tool_response` as claude's: the lines it read of the file
//! (`offset`, `limit`) and how many the file has. A `builtin` step with `"subagent": true` is
//! one a subagent made: its hook input has `agent_id` and `agent_type`, as claude's does.
//!
//! Given `--include-partial-messages`, a `builtin` or `tool` step whose input has a path
//! (`file_path` or `path`) and a text (`content` or `text`) first plays what the real `claude`
//! sends while it writes (measured, claude 2.1.332): `system/status: requesting`, a thinking
//! block at index 0, then the tool block at index 1: its `content_block_start` naming the
//! tool, the input JSON in fragments (the path split over four, the text in about a hundred),
//! its `content_block_stop`; the full `assistant` line follows as always. A step's `pause_ms`
//! waits that long between fragments. Without the flag, only the full line is sent.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    write_to_env_file("FAKE_LACKEY_ARGS", &args.join("\n"));
    write_to_env_file(
        "FAKE_LACKEY_TOKEN",
        &std::env::var("LACKEY_TOKEN").unwrap_or_default(),
    );
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let mut first = String::new();
    let _ = input.read_line(&mut first);
    write_to_env_file("FAKE_LACKEY_STDIN", &first);
    let script: Value = std::env::var("FAKE_LACKEY_SCRIPT")
        .ok()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| json!({}));
    let session = match flag(&args, "--resume") {
        Some(id) if Sessions::total(&id).is_none() => {
            let default = format!("No conversation found with session ID: {id}");
            eprintln!("{}", Sessions::words_for_a_gone_one().unwrap_or(default));
            std::process::exit(1);
        }
        Some(id) => id,
        None => script["session"]
            .as_str()
            .unwrap_or("fake-session")
            .to_string(),
    };
    emit(json!({ "type": "system", "subtype": "init", "session_id": session }));
    let mut mcp = flag(&args, "--mcp-config").and_then(|config| Mcp::start(&config));
    let hooks = flag(&args, "--settings")
        .and_then(|settings| serde_json::from_str::<Value>(&settings).ok())
        .unwrap_or_else(|| json!({}));
    let allowed = flag(&args, "--allowedTools").unwrap_or_default();
    let steps = script["steps"].as_array().cloned().unwrap_or_default();
    let partial = args.iter().any(|arg| arg == "--include-partial-messages");
    if partial {
        emit(requesting());
    }
    let mut denials = Vec::new();
    for step in &steps {
        if play(step, mcp.as_mut(), &hooks, &allowed, &mut denials, partial) == Go::Stop {
            break;
        }
    }
    let total = Sessions::total(&session).unwrap_or(0.0) + script["cost"].as_f64().unwrap_or(0.01);
    Sessions::keep(&session, total);
    emit(json!({
        "type": "result", "subtype": "success",
        "is_error": script["is_error"].as_bool().unwrap_or(false),
        "result": script["result"].as_str().unwrap_or(""),
        "total_cost_usd": total,
        "num_turns": steps.len(), "session_id": session,
        "permission_denials": denials,
    }));
    run_hook(&hooks, "Stop", json!({ "hook_event_name": "Stop" }));
    if script["hang"].as_bool() == Some(true) {
        std::thread::sleep(std::time::Duration::from_secs(600));
    }
    // the turn is over: wait for the input to close, as the real one does
    let mut rest = String::new();
    while input.read_line(&mut rest).map(|n| n > 0).unwrap_or(false) {
        rest.clear();
    }
}

#[derive(PartialEq)]
enum Go {
    On,
    Stop,
}

fn play(
    step: &Value,
    mcp: Option<&mut Mcp>,
    hooks: &Value,
    allowed: &str,
    denials: &mut Vec<Value>,
    partial: bool,
) -> Go {
    if let Some(text) = step["text"].as_str() {
        emit(assistant(json!({ "type": "text", "text": text })));
    } else if let Some(name) = step["tool"].as_str() {
        let full = format!("mcp__lackey__{name}");
        if partial {
            stream_partial(&full, &step["arguments"], step["pause_ms"].as_u64());
        }
        emit(assistant(
            json!({ "type": "tool_use", "id": "u", "name": full, "input": step["arguments"] }),
        ));
        if !allows(allowed, &full) {
            log(json!({ "denied": name }));
            denials.push(json!({ "tool_name": full, "tool_input": step["arguments"] }));
            return Go::On;
        }
        let result = mcp.map(|mcp| mcp.call(name, step["arguments"].clone()));
        log(json!({ "tool": name, "result": result }));
        return after_tool(
            hooks,
            &full,
            json!({ "hook_event_name": "PostToolUse", "tool_name": full }),
        );
    } else if let Some(name) = step["builtin"].as_str() {
        if partial {
            stream_partial(name, &step["input"], step["pause_ms"].as_u64());
        }
        emit(assistant(
            json!({ "type": "tool_use", "id": "u", "name": name, "input": step["input"] }),
        ));
        let mut done = json!({
            "session_id": "fake-session",
            "cwd": std::env::current_dir().unwrap().to_string_lossy(),
            "hook_event_name": "PostToolUse",
            "tool_name": name,
            "tool_input": step["input"],
            "tool_use_id": "toolu_fake",
        });
        if name == "Read" {
            done["tool_response"] = read_response(&step["input"]);
        }
        // a tool call from within a subagent, as claude's hook input marks one
        if step["subagent"] == json!(true) {
            done["agent_id"] = json!("a5e2c9f1");
            done["agent_type"] = json!("general-purpose");
        }
        return after_tool(hooks, name, done);
    } else if let Some(command) = step["bash"].as_str() {
        let input = json!({ "command": command });
        if asks_every_time(hooks, "Bash") || !counted_read_only(command) {
            let asked = mcp
                .map(|mcp| mcp.call("permission", json!({ "tool_name": "Bash", "input": input })));
            log(json!({ "permission": asked, "command": command }));
        } else {
            log(json!({ "ran_unasked": command }));
        }
        emit(assistant(
            json!({ "type": "tool_use", "id": "u", "name": "Bash", "input": input }),
        ));
        return after_tool(
            hooks,
            "Bash",
            json!({ "hook_event_name": "PostToolUse", "tool_name": "Bash" }),
        );
    } else if let Some(ms) = step["sleep_ms"].as_u64() {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
    Go::On
}

/// Whether `--allowedTools` names the tool, itself or by a `prefix*` pattern.
fn allows(allowed: &str, tool: &str) -> bool {
    allowed.split(',').any(|rule| match rule.strip_suffix('*') {
        Some(prefix) => tool.starts_with(prefix),
        None => rule == tool,
    })
}

/// The sessions the fake has run, one file each in `FAKE_LACKEY_SESSIONS`: the session's
/// total cost so far.
struct Sessions;

impl Sessions {
    /// What a test wants said of a session that is gone (the file `gone.text` beside the
    /// sessions), for a `claude` that words it another way.
    fn words_for_a_gone_one() -> Option<String> {
        std::fs::read_to_string(Sessions::file("gone")?.with_extension("text")).ok()
    }

    fn total(id: &str) -> Option<f64> {
        let text = std::fs::read_to_string(Sessions::file(id)?).ok()?;
        text.trim().parse().ok()
    }

    fn keep(id: &str, total: f64) {
        if let Some(file) = Sessions::file(id) {
            let _ = std::fs::write(file, total.to_string());
        }
    }

    fn file(id: &str) -> Option<std::path::PathBuf> {
        let folder = std::env::var("FAKE_LACKEY_SESSIONS").ok()?;
        Some(std::path::Path::new(&folder).join(format!("{id}.total")))
    }
}

/// Whether the settings ask about every call of the tool (`"permissions": {"ask": ["Bash"]}`).
fn asks_every_time(settings: &Value, tool: &str) -> bool {
    settings["permissions"]["ask"]
        .as_array()
        .is_some_and(|asked| asked.iter().any(|rule| rule == tool))
}

/// A few of the commands the real `claude` runs unasked as read-only.
fn counted_read_only(command: &str) -> bool {
    let program = command.split_whitespace().next().unwrap_or_default();
    ["cat", "head", "tail", "grep", "ls", "find", "git", "wc"].contains(&program)
}

/// What the real `Read` reports to its `PostToolUse` hook as `tool_response` (measured from a
/// claude session's `toolUseResult`): the file's lines from `offset` (from 1), at most `limit`
/// of them, and how many it has. The path is made absolute, as the real one reports it.
fn read_response(input: &Value) -> Value {
    let path = input["file_path"].as_str().unwrap_or_default();
    let full = std::env::current_dir().unwrap().join(path);
    let text = std::fs::read_to_string(&full).unwrap_or_default();
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let start = input["offset"].as_u64().unwrap_or(1).max(1) as usize;
    let limit = input["limit"]
        .as_u64()
        .map_or(lines.len(), |limit| limit as usize);
    let shown: Vec<&str> = lines.iter().skip(start - 1).take(limit).copied().collect();
    json!({
        "type": "text",
        "file": {
            "filePath": full.to_string_lossy(),
            // as claude 2.1.332's `Read` shows a file: CRLF as LF, no byte-order mark
            "content": shown.concat().replace("\r\n", "\n").trim_start_matches('\u{feff}'),
            "numLines": shown.len(),
            "startLine": start,
            "totalLines": lines.len(),
        }
    })
}

/// Runs the `PostToolUse` hook with what the tool did on its input; a hook that answers
/// `continue: false` stops the steps.
fn after_tool(hooks: &Value, tool: &str, done: Value) -> Go {
    let output = run_hook(hooks, "PostToolUse", done);
    log(json!({ "hook": "PostToolUse", "after": tool, "output": output }));
    let stops = serde_json::from_str::<Value>(&output)
        .is_ok_and(|output| output["continue"] == json!(false));
    if stops { Go::Stop } else { Go::On }
}

fn requesting() -> Value {
    json!({ "type": "system", "subtype": "status", "status": "requesting" })
}

/// The `stream_event` lines of a tool call whose input has a path and a text, as measured.
fn stream_partial(tool: &str, input: &Value, pause_ms: Option<u64>) {
    let Some(json) = input_json_with_the_path_first(input) else {
        return;
    };
    emit(requesting());
    emit(stream_event(
        0,
        json!({ "type": "content_block_start", "content_block": { "type": "thinking", "thinking": "" } }),
    ));
    emit(stream_event(
        0,
        json!({ "type": "content_block_delta", "delta": { "type": "thinking_delta", "thinking": "Let me write it." } }),
    ));
    emit(stream_event(0, json!({ "type": "content_block_stop" })));
    emit(stream_event(
        1,
        json!({ "type": "content_block_start",
               "content_block": { "type": "tool_use", "id": "u", "name": tool, "input": {} } }),
    ));
    for fragment in fragments_of(&json) {
        emit(stream_event(
            1,
            json!({ "type": "content_block_delta",
                   "delta": { "type": "input_json_delta", "partial_json": fragment } }),
        ));
        if let Some(ms) = pause_ms {
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
    }
    emit(stream_event(1, json!({ "type": "content_block_stop" })));
}

fn stream_event(index: u64, mut event: Value) -> Value {
    event["index"] = json!(index);
    json!({ "type": "stream_event", "event": event, "session_id": "fake-session",
            "parent_tool_use_id": null })
}

/// The input as JSON text with the path key first, as `claude` writes it (a `Value` sorts its
/// keys). `None` for an input with no path and no text.
fn input_json_with_the_path_first(input: &Value) -> Option<String> {
    let object = input.as_object()?;
    let path_key = ["file_path", "path"]
        .into_iter()
        .find(|key| object.contains_key(*key))?;
    object
        .keys()
        .find(|key| ["content", "text"].contains(&key.as_str()))?;
    let others = object.iter().filter(|(key, _)| key.as_str() != path_key);
    let pairs = std::iter::once((path_key, &object[path_key]))
        .chain(others.map(|(key, value)| (key.as_str(), value)));
    let pairs: Vec<String> = pairs
        .map(|(key, value)| format!("\"{key}\": {value}"))
        .collect();
    Some(format!("{{{}}}", pairs.join(", ")))
}

/// The JSON text cut as `claude` sends it: its first part (the opening, the path key and the
/// start of its value) in four pieces, the rest in about a hundred.
fn fragments_of(json: &str) -> Vec<String> {
    let chars: Vec<char> = json.chars().collect();
    let path_ends = json.find("\", ").unwrap_or(chars.len().min(40));
    let path_ends = json[..path_ends].chars().count().max(4);
    let piece = |from: usize, to: usize| chars[from..to].iter().collect::<String>();
    let mut cuts: Vec<usize> = (1..=4).map(|n| path_ends * n / 4).collect();
    let rest = chars.len() - path_ends;
    let step = (rest / 100).max(1);
    cuts.extend((path_ends + step..chars.len()).step_by(step));
    cuts.push(chars.len());
    cuts.dedup();
    let mut from = 0;
    cuts.into_iter()
        .map(|to| {
            let fragment = piece(from, to);
            from = to;
            fragment
        })
        .collect()
}

fn assistant(block: Value) -> Value {
    json!({ "type": "assistant", "parent_tool_use_id": null, "message": { "content": [block] } })
}

fn emit(message: Value) {
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{message}");
    let _ = out.flush();
}

fn log(entry: Value) {
    let Ok(path) = std::env::var("FAKE_LACKEY_LOG") else {
        return;
    };
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path);
    if let Ok(mut file) = file {
        let _ = writeln!(file, "{entry}");
    }
}

fn write_to_env_file(var: &str, text: &str) {
    if let Ok(path) = std::env::var(var) {
        let _ = std::fs::write(path, text);
    }
}

fn flag(args: &[String], name: &str) -> Option<String> {
    let at = args.iter().position(|arg| arg == name)?;
    args.get(at + 1).cloned()
}

/// Runs the first hook command for the event with the input on its stdin; its stdout.
fn run_hook(hooks: &Value, event: &str, input: Value) -> String {
    let Some(command) = hooks["hooks"][event][0]["hooks"][0]["command"].as_str() else {
        return String::new();
    };
    let words = words_of(command);
    let Some((program, args)) = words.split_first() else {
        return String::new();
    };
    let child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn();
    let Ok(mut child) = child else {
        return String::new();
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = writeln!(stdin, "{input}");
    }
    child
        .wait_with_output()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .unwrap_or_default()
}

/// A command line's words, split as a POSIX shell does for what `helper_command` writes:
/// single quotes hold anything, and a backslash outside them keeps the next character.
fn words_of(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => quoted = !quoted,
            '\\' if !quoted => word.extend(chars.next()),
            ' ' if !quoted => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// The MCP server of `--mcp-config`, started and initialized.
struct Mcp {
    _child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    next_id: u64,
}

impl Mcp {
    fn start(config: &str) -> Option<Mcp> {
        let config: Value = serde_json::from_str(config).ok()?;
        let server = config["mcpServers"]["lackey"].clone();
        let mut command = Command::new(server["command"].as_str()?);
        let args: Vec<String> = server["args"]
            .as_array()?
            .iter()
            .filter_map(|arg| arg.as_str().map(String::from))
            .collect();
        command
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        for (name, value) in server["env"].as_object().into_iter().flatten() {
            command.env(name, value.as_str().unwrap_or_default());
        }
        let mut child = command.spawn().ok()?;
        let mut mcp = Mcp {
            input: child.stdin.take()?,
            output: BufReader::new(child.stdout.take()?),
            _child: child,
            next_id: 0,
        };
        mcp.request(
            "initialize",
            json!({ "protocolVersion": "2025-06-18", "capabilities": {} }),
        )?;
        let _ = writeln!(
            mcp.input,
            "{}",
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })
        );
        Some(mcp)
    }

    fn request(&mut self, method: &str, params: Value) -> Option<Value> {
        self.next_id += 1;
        let message =
            json!({ "jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params });
        writeln!(self.input, "{message}").ok()?;
        self.input.flush().ok()?;
        let mut line = String::new();
        self.output.read_line(&mut line).ok()?;
        serde_json::from_str::<Value>(&line)
            .ok()
            .map(|reply| reply["result"].clone())
    }

    /// A tool's result: `{"text": …, "is_error": …}`.
    fn call(&mut self, name: &str, arguments: Value) -> Value {
        match self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        ) {
            Some(result) => json!({
                "text": result["content"][0]["text"],
                "is_error": result["isError"],
            }),
            None => json!({ "text": "no reply", "is_error": true }),
        }
    }
}
