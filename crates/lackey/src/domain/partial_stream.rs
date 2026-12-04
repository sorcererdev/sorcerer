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
use std::time::Duration;

use serde_json::Value;

use super::agent_event::{AgentEvent, events_of_message};

/// A progress event is passed on at most this often.
const AT_MOST_EVERY: Duration = Duration::from_millis(500);

/// The keys a file-writing tool names its path by: the built-in `Write`'s, then `write_file`'s.
const PATH_KEYS: [&str; 2] = ["file_path", "path"];

/// The keys it names the file's text by: the built-in `Write`'s, then `write_file`'s.
const TEXT_KEYS: [&str; 2] = ["content", "text"];

/// A call whose path and text have not both begun within its first 4096 bytes of input is
/// not writing a file the reader can follow (a `Bash` command, a subagent's prompt, an `Edit`)
/// and is let go, so the keys are never searched for in a long input at every fragment.
const KEYS_WITHIN: usize = 4096;

/// Reads the stream line by line, one reader per run. A `stream_event` line becomes at most a
/// `Composing` event; any other line is read as `events_of_line` reads it.
///
/// Example: the fragments `{"file_path": "/p/g` and `en.txt", "content": "a\nb\n` of one block,
/// read half a second apart, give `Composing { tool: "Write", path: "/p/gen.txt", lines: 2 }`.
#[derive(Default)]
pub struct PartialStreamReader {
    /// The tool calls being written, by the index of their block.
    blocks: HashMap<u64, ToolInput>,
    /// When the last progress event was passed on, as the time since the run began.
    last_passed: Option<Duration>,
}

impl PartialStreamReader {
    /// The events of one line, read `now` after the run began.
    pub fn events_of(&mut self, line: &str, now: Duration) -> Vec<AgentEvent> {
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
    fn composing_of(&mut self, message: &Value, now: Duration) -> Option<AgentEvent> {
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

    /// News held back because the last was passed on too recently is not lost: it is told
    /// with the first fragment after the half second, even when that fragment adds no line.
    fn add_fragment(&mut self, index: u64, delta: &Value, now: Duration) -> Option<AgentEvent> {
        let fragment = delta["partial_json"].as_str()?;
        let block = self.blocks.get_mut(&index)?;
        if block.add(fragment) == Following::LetGo {
            self.blocks.remove(&index);
            return None;
        }
        let news = block.news()?;
        let due = self
            .last_passed
            .is_none_or(|passed| now.saturating_sub(passed) >= AT_MOST_EVERY);
        if !due {
            return None;
        }
        self.last_passed = Some(now);
        Some(block.tell(news))
    }
}

/// Whether a tool call is still worth following after a fragment.
#[derive(Debug, PartialEq, Eq)]
enum Following {
    On,
    /// Its path and text did not both begin within `KEYS_WITHIN` bytes.
    LetGo,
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

    /// Takes one more fragment, and says whether the call is still worth following.
    fn add(&mut self, fragment: &str) -> Following {
        self.json.push_str(fragment);
        if self.path.is_none() {
            self.path = PATH_KEYS
                .iter()
                .find_map(|key| string_value(&self.json, key));
        }
        self.text.read_more(&self.json);
        let keys_missing = self.path.is_none() || !self.text.began();
        if keys_missing && self.json.len() > KEYS_WITHIN {
            Following::LetGo
        } else {
            Following::On
        }
    }

    /// The file and its whole lines so far, when its text has begun and that was not told yet.
    /// A call with a path but no text (`Read`, a `Grep` in a folder) is no file being written.
    fn news(&self) -> Option<(String, usize)> {
        let path = self.path.clone().filter(|_| self.text.began())?;
        let news = (path, self.text.lines);
        (self.told.as_ref() != Some(&news)).then_some(news)
    }

    fn tell(&mut self, news: (String, usize)) -> AgentEvent {
        self.told = Some(news.clone());
        AgentEvent::Composing {
            tool: self.tool.clone(),
            path: news.0,
            lines: news.1,
        }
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

    fn began(&self) -> bool {
        self.starts_at.is_some()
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
/// match, since its closing quote is preceded by a backslash; `"key"` as a value (no colon
/// after it) is passed over for a later one.
fn value_starts_at(json: &str, key: &str) -> Option<usize> {
    let name = format!("\"{key}\"");
    json.match_indices(&name).find_map(|(at, _)| {
        let rest = json[at + name.len()..].trim_start();
        let rest = rest.strip_prefix(':')?.trim_start();
        rest.strip_prefix('"')?;
        Some(json.len() - rest.len() + 1)
    })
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
        lines
            .iter()
            .enumerate()
            .flat_map(|(at, line)| reader.events_of(line, Duration::from_secs(at as u64)))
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
            fragment(1, "en.txt\", \"content\": \"import os\\nx"),
            fragment(1, " = 1\\ny = 2\\n"),
            fragment(1, "z = 3\"}"),
        ]
        .map(|line| line.to_string());
        assert_eq!(
            read_all(&lines),
            [
                composing("Write", "/private/tmp/claude-501/lackey-measure/gen.txt", 1),
                composing("Write", "/private/tmp/claude-501/lackey-measure/gen.txt", 3),
            ]
        );
    }

    #[test]
    fn a_newline_split_between_two_fragments_is_counted_once() {
        let lines = [
            start(0, "mcp__lackey__write_file"),
            fragment(0, "{\"path\": \"a.txt\", \"text\": \"a\\"),
            fragment(0, "nb\\\\nc\\n\"}"),
        ];
        // the backslash at the end of the first fragment is half a newline: nothing yet; then
        // the `\n` it completes and the last one are counted, `\\n` (a backslash, then n) is not
        assert_eq!(
            read_all(&lines),
            [
                composing("mcp__lackey__write_file", "a.txt", 0),
                composing("mcp__lackey__write_file", "a.txt", 2),
            ]
        );
    }

    #[test]
    fn deltas_of_another_block_index_are_kept_apart() {
        let lines = [
            start(1, "Write"),
            start(2, "Write"),
            fragment(1, "{\"file_path\": \"one.txt\", \"content\": \"a\\nb\\n"),
            fragment(2, "{\"file_path\": \"two.txt\", \"content\": \"c\\n"),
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
                composing("Write", "one.txt", 2),
                composing("Write", "two.txt", 1),
                composing("Write", "one.txt", 3),
            ]
        );
    }

    #[test]
    fn partial_events_are_passed_on_at_most_twice_a_second() {
        let mut reader = PartialStreamReader::default();
        let at = Duration::from_millis;
        reader.events_of(&start(1, "Write"), at(0));
        let first = fragment(1, "{\"file_path\": \"a.txt\", \"content\": \"x\\n");
        assert_eq!(reader.events_of(&first, at(0)).len(), 1);
        // fifty fragments a second: only the one 500 ms after the last passed is told
        let told: Vec<_> = (1..=30u64)
            .flat_map(|n| reader.events_of(&fragment(1, "x\\n"), at(n * 20)))
            .collect();
        assert_eq!(told, [composing("Write", "a.txt", 26)]);
        assert_eq!(reader.events_of(&fragment(1, "x\\n"), at(1100)).len(), 1);
    }

    #[test]
    fn a_call_with_a_path_but_no_text_is_not_told() {
        let lines = [
            start(1, "Grep"),
            fragment(1, "{\"pattern\": \"Slot\", \"path\": \"src\"}"),
            start(2, "Read"),
            fragment(2, "{\"file_path\": \"a.txt\"}"),
        ];
        assert!(read_all(&lines).is_empty());
    }

    #[test]
    fn news_held_back_by_the_throttle_is_told_once_due() {
        let mut reader = PartialStreamReader::default();
        let at = Duration::from_millis;
        reader.events_of(&start(1, "Write"), at(0));
        let one = fragment(1, "{\"file_path\": \"one.txt\", \"content\": \"a\\n\"}");
        assert_eq!(reader.events_of(&one, at(0)).len(), 1);
        reader.events_of(&start(2, "Write"), at(100));
        let two = fragment(2, "{\"file_path\": \"two.txt\", \"content\": \"b");
        assert!(reader.events_of(&two, at(100)).is_empty());
        // no new line in this fragment, yet the file it is writing has not been told
        assert_eq!(
            reader.events_of(&fragment(2, "c"), at(600)),
            [composing("Write", "two.txt", 0)]
        );
    }

    #[test]
    fn a_call_whose_path_and_text_have_not_begun_within_4_kb_is_let_go() {
        let long_command = "x".repeat(KEYS_WITHIN);
        let lines = [
            start(1, "Bash"),
            fragment(1, &format!("{{\"command\": \"{long_command}")),
            fragment(1, "\", \"path\": \"a.txt\", \"text\": \"b\\n"),
        ];
        assert!(read_all(&lines).is_empty());
    }

    #[test]
    fn a_key_name_used_as_a_value_is_passed_over_and_an_escaped_quote_kept() {
        let lines = [
            start(0, "mcp__lackey__write_file"),
            fragment(
                0,
                "{\"why\": \"path\", \"path\": \"say \\\"hi\\\".txt\", \"text\": \"a\\n",
            ),
        ];
        assert_eq!(
            read_all(&lines),
            [composing("mcp__lackey__write_file", "say \"hi\".txt", 1)]
        );
    }

    #[test]
    fn a_block_that_stopped_is_forgotten_and_a_subagents_block_is_not_ours() {
        let mut reader = PartialStreamReader::default();
        let now = Duration::ZERO;
        reader.events_of(&start(1, "Write"), now);
        reader.events_of(&event(1, json!({ "type": "content_block_stop" })), now);
        let late = fragment(1, "{\"file_path\": \"a.txt\"}");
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
        let now = Duration::ZERO;
        assert_eq!(
            reader.events_of(&status.to_string(), now),
            [AgentEvent::Thinking]
        );
        assert!(reader.events_of("not json", now).is_empty());
    }
}
