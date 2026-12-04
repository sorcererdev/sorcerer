//! The partial messages of the stream: `claude` sends them only with `--include-partial-messages`,
//! as `stream_event` lines that wrap the model's own stream. They are the only news while a
//! long file is being written: the full `assistant` line for the call arrives after the last
//! fragment.
//!
//! What was measured (claude 2.1.332): a `content_block_start` of a `tool_use` block names the
//! tool before any input; each `content_block_delta` of type `input_json_delta` adds a
//! `partial_json` fragment, and the fragments joined are the tool's input JSON, the path
//! first, then the text, about fifty fragments a second, a newline inside the text written as
//! `\n`; a `content_block_stop` ends the block. Blocks (a thinking block may come first) are
//! told apart by their `index`.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::agent_event::{AgentEvent, events_of_message};

/// A progress event is passed on at most this often.
const AT_MOST_EVERY: Duration = Duration::from_millis(500);

/// The keys a file-writing tool names its path by: the built-in `Write`'s, then `write_file`'s.
const PATH_KEYS: [&str; 2] = ["file_path", "path"];

/// The keys it names the file's text by: the built-in `Write`'s, then `write_file`'s.
const TEXT_KEYS: [&str; 2] = ["content", "text"];

/// Reads the stream line by line, one reader per run. A `stream_event` line becomes at most a
/// `Composing` event; any other line is read as `events_of_line` reads it.
///
/// Example: the fragments `{"file_path": "/p/g` and `en.py", "content": "a\nb\n` of one block,
/// read half a second apart, give `Composing { tool: "Write", path: "/p/gen.py", lines: 2 }`.
#[derive(Default)]
pub struct PartialStreamReader {
    /// The tool calls being written, by the index of their block.
    blocks: HashMap<u64, ToolInput>,
    /// When the last progress event was passed on.
    last_passed: Option<Instant>,
}

impl PartialStreamReader {
    /// The events of one line, read at `now`.
    pub fn events_of(&mut self, line: &str, now: Instant) -> Vec<AgentEvent> {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            return Vec::new();
        };
        match message["type"].as_str() {
            Some("stream_event") => self.composing_of(&message, now).into_iter().collect(),
            _ => events_of_message(&message),
        }
    }

    /// What a `stream_event` line says about a file being written, when it says something new
    /// and the last such news was passed on at least half a second ago. A subagent's blocks
    /// are not the task's own and are left alone.
    fn composing_of(&mut self, message: &Value, now: Instant) -> Option<AgentEvent> {
        if !message["parent_tool_use_id"].is_null() {
            return None;
        }
        let event = &message["event"];
        let index = event["index"].as_u64()?;
        match event["type"].as_str()? {
            "content_block_start" => self.start_block(index, &event["content_block"]),
            "content_block_stop" => drop(self.blocks.remove(&index)),
            "content_block_delta" => return self.add_fragment(index, &event["delta"], now),
            _ => {}
        }
        None
    }

    fn start_block(&mut self, index: u64, block: &Value) {
        if block["type"] == "tool_use" {
            let tool = block["name"].as_str().unwrap_or_default();
            self.blocks.insert(index, ToolInput::of(tool));
        }
    }

    fn add_fragment(&mut self, index: u64, delta: &Value, now: Instant) -> Option<AgentEvent> {
        let fragment = delta["partial_json"].as_str()?;
        let block = self.blocks.get_mut(&index)?;
        let news = block.add(fragment)?;
        let due = self
            .last_passed
            .is_none_or(|passed| now.duration_since(passed) >= AT_MOST_EVERY);
        due.then(|| {
            self.last_passed = Some(now);
            news
        })
    }
}

/// The input JSON of one tool call, as far as its fragments have come.
struct ToolInput {
    tool: String,
    json: String,
    path: Option<String>,
    text: TextSoFar,
    /// What was last told, so the same news is not told twice.
    told: Option<(String, usize)>,
}

impl ToolInput {
    fn of(tool: &str) -> ToolInput {
        ToolInput {
            tool: tool.to_string(),
            json: String::new(),
            path: None,
            text: TextSoFar::default(),
            told: None,
        }
    }

    /// Takes one more fragment; what is now known of the file, when that is news.
    fn add(&mut self, fragment: &str) -> Option<AgentEvent> {
        self.json.push_str(fragment);
        if self.path.is_none() {
            self.path = PATH_KEYS
                .iter()
                .find_map(|key| string_value(&self.json, key));
        }
        self.text.read_more(&self.json);
        let path = self.path.clone()?;
        let now = (path, self.text.lines);
        if self.told.as_ref() == Some(&now) {
            return None;
        }
        self.told = Some(now.clone());
        Some(AgentEvent::Composing {
            tool: self.tool.clone(),
            path: now.0,
            lines: now.1,
        })
    }
}

/// The file's text as it has come, counted as it arrives: only the whole lines, never the text
/// itself, so a long file is not scanned again at each fragment.
#[derive(Default)]
struct TextSoFar {
    /// Where the text's first character is in the JSON, once its key has come.
    starts_at: Option<usize>,
    /// How far into the JSON has been counted.
    counted_to: usize,
    /// The last character counted was a backslash, so the next one is escaped.
    escaping: bool,
    /// The text's closing quote has come.
    ended: bool,
    /// The newlines (`\n` escapes, not `\\n`) in the text so far.
    lines: usize,
}

impl TextSoFar {
    /// Counts what came since the last call: `json` is the whole input so far.
    fn read_more(&mut self, json: &str) {
        if self.ended || !self.found_the_start(json) {
            return;
        }
        for byte in json.bytes().skip(self.counted_to) {
            match (self.escaping, byte) {
                (true, b'n') => self.lines += 1,
                (false, b'\\') => {
                    self.escaping = true;
                    continue;
                }
                (false, b'"') => {
                    self.ended = true;
                    break;
                }
                _ => {}
            }
            self.escaping = false;
        }
        self.counted_to = json.len();
    }

    /// Whether the text's key and opening quote have come (counting starts just after).
    fn found_the_start(&mut self, json: &str) -> bool {
        if self.starts_at.is_none() {
            self.starts_at = TEXT_KEYS.iter().find_map(|key| value_starts_at(json, key));
            self.counted_to = self.starts_at.unwrap_or(0);
        }
        self.starts_at.is_some()
    }
}

/// The string value of a top-level key, once its closing quote has come: `{"path": "a\nb"}`
/// has `path` = `a` and a newline and `b`.
fn string_value(json: &str, key: &str) -> Option<String> {
    let start = value_starts_at(json, key)?;
    let mut escaping = false;
    for (offset, c) in json[start..].char_indices() {
        match c {
            _ if escaping => escaping = false,
            '\\' => escaping = true,
            '"' => {
                let raw = &json[start - 1..=start + offset];
                return serde_json::from_str(raw).ok();
            }
            _ => {}
        }
    }
    None
}

/// Where the first character of the string value of `key` is: after `"key"`, a colon and the
/// opening quote, with any spaces between. An escaped `\"key\"` inside another string does not
/// match, since its closing quote is preceded by a backslash.
fn value_starts_at(json: &str, key: &str) -> Option<usize> {
    let name = format!("\"{key}\"");
    let after_name = json.find(&name)? + name.len();
    let rest = json[after_name..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    rest.strip_prefix('"')?;
    Some(json.len() - rest.len() + 1)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn event(index: u64, event: Value) -> String {
        let mut event = event;
        event["index"] = json!(index);
        json!({ "type": "stream_event", "parent_tool_use_id": null, "event": event }).to_string()
    }

    fn start(index: u64, tool: &str) -> String {
        event(
            index,
            json!({ "type": "content_block_start",
                    "content_block": { "type": "tool_use", "name": tool, "input": {} } }),
        )
    }

    fn fragment(index: u64, partial_json: &str) -> String {
        event(
            index,
            json!({ "type": "content_block_delta",
                    "delta": { "type": "input_json_delta", "partial_json": partial_json } }),
        )
    }

    /// Reads every line a second after the one before, so the throttle lets each pass.
    fn read_all(lines: &[String]) -> Vec<AgentEvent> {
        let mut reader = PartialStreamReader::default();
        let begun = Instant::now();
        lines
            .iter()
            .enumerate()
            .flat_map(|(at, line)| reader.events_of(line, begun + Duration::from_secs(at as u64)))
            .collect()
    }

    fn composing(tool: &str, path: &str, lines: usize) -> AgentEvent {
        AgentEvent::Composing {
            tool: tool.into(),
            path: path.into(),
            lines,
        }
    }

    #[test]
    fn partial_tool_input_says_the_file_and_the_lines_so_far() {
        // the measured shape: the path split over four fragments, then the text
        let lines = [
            start(1, "Write"),
            fragment(1, ""),
            fragment(1, "{\"file_path\": \"/private/t"),
            fragment(1, "mp/claude-501/"),
            fragment(1, "lackey-measure/g"),
            fragment(1, "en.py\", \"content\": \"import os\\nx"),
            fragment(1, " = 1\\ny = 2\\n"),
            fragment(1, "z = 3\"}"),
        ]
        .map(|line| line.to_string());
        assert_eq!(
            read_all(&lines),
            [
                composing("Write", "/private/tmp/claude-501/lackey-measure/gen.py", 1),
                composing("Write", "/private/tmp/claude-501/lackey-measure/gen.py", 3),
            ]
        );
    }

    #[test]
    fn a_newline_split_between_two_fragments_is_counted_once() {
        let lines = [
            start(0, "mcp__lackey__write_file"),
            fragment(0, "{\"path\": \"a.py\", \"text\": \"a\\"),
            fragment(0, "nb\\\\nc\\n\"}"),
        ];
        // the backslash at the end of the first fragment is half a newline: nothing yet; then
        // the `\n` it completes and the last one are counted, `\\n` (a backslash, then n) is not
        assert_eq!(
            read_all(&lines),
            [
                composing("mcp__lackey__write_file", "a.py", 0),
                composing("mcp__lackey__write_file", "a.py", 2),
            ]
        );
    }

    #[test]
    fn deltas_of_another_block_index_are_kept_apart() {
        let lines = [
            start(1, "Write"),
            start(2, "Write"),
            fragment(1, "{\"file_path\": \"one.py\", \"content\": \"a\\nb\\n"),
            fragment(2, "{\"file_path\": \"two.py\", \"content\": \"c\\n"),
            fragment(1, "c\\n"),
            // a thinking block's deltas are no tool input
            event(
                0,
                json!({ "type": "content_block_delta",
                             "delta": { "type": "thinking_delta", "thinking": "hmm" } }),
            ),
        ];
        assert_eq!(
            read_all(&lines),
            [
                composing("Write", "one.py", 2),
                composing("Write", "two.py", 1),
                composing("Write", "one.py", 3),
            ]
        );
    }

    #[test]
    fn partial_events_are_passed_on_at_most_twice_a_second() {
        let mut reader = PartialStreamReader::default();
        let begun = Instant::now();
        let at = |ms| begun + Duration::from_millis(ms);
        reader.events_of(&start(1, "Write"), at(0));
        let first = fragment(1, "{\"file_path\": \"a.py\", \"content\": \"x\\n");
        assert_eq!(reader.events_of(&first, at(0)).len(), 1);
        // fifty fragments a second: only the one 500 ms after the last passed is told
        let told: Vec<_> = (1..=30u64)
            .flat_map(|n| reader.events_of(&fragment(1, "x\\n"), at(n * 20)))
            .collect();
        assert_eq!(told, [composing("Write", "a.py", 26)]);
        assert_eq!(reader.events_of(&fragment(1, "x\\n"), at(1100)).len(), 1);
    }

    #[test]
    fn a_block_that_stopped_is_forgotten_and_a_subagents_block_is_not_ours() {
        let mut reader = PartialStreamReader::default();
        let now = Instant::now();
        reader.events_of(&start(1, "Write"), now);
        reader.events_of(&event(1, json!({ "type": "content_block_stop" })), now);
        let late = fragment(1, "{\"file_path\": \"a.py\"}");
        assert!(reader.events_of(&late, now).is_empty());
        let subagent = start(1, "Write").replace(
            "\"parent_tool_use_id\":null",
            "\"parent_tool_use_id\":\"u7\"",
        );
        reader.events_of(&subagent, now);
        assert!(reader.events_of(&late, now).is_empty());
    }

    #[test]
    fn a_line_that_is_not_a_partial_one_is_read_as_ever() {
        let mut reader = PartialStreamReader::default();
        let status = json!({ "type": "system", "subtype": "status", "status": "requesting" });
        let now = Instant::now();
        assert_eq!(
            reader.events_of(&status.to_string(), now),
            [AgentEvent::Thinking]
        );
        assert!(reader.events_of("not json", now).is_empty());
    }
}
