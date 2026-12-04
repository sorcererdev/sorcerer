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
        block.input.read(fragment);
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

/// One tool call being written: its name, its input so far, and what was last told of it.
struct ToolInput {
    tool: String,
    input: InputSoFar,
    /// What was last told, so the same news is not told twice.
    told: Option<(String, usize)>,
}

impl ToolInput {
    fn of(tool: &str) -> ToolInput {
        ToolInput {
            tool: tool.to_string(),
            input: InputSoFar::default(),
            told: None,
        }
    }

    /// The file and its whole lines so far, when its text has begun and that was not told yet.
    /// A call with a path but no text (`Read`, a `Grep` in a folder) is no file being written.
    fn news(&self) -> Option<(String, usize)> {
        let path = self.input.path.clone().filter(|_| self.input.text_began)?;
        let news = (path, self.input.lines);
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

/// A tool call's input JSON as far as its fragments have come, read as they arrive: each byte
/// is looked at once, when its fragment comes, however long the input grows. Only the top
/// level of the object is read: its keys, the path's value whole, and the newlines of the
/// text's value; keys inside nested objects and arrays are not the call's own.
///
/// Example: `{"why": "path", "path": "a.txt", "text": "x\ny\n` read in any number of
/// fragments has the path `a.txt`, its text begun, and 2 lines; the `"path"` given as a value
/// is no key.
#[derive(Default)]
struct InputSoFar {
    /// The fragments joined; the path and the keys are cut from it once they close.
    json: String,
    /// How deep in objects and arrays the next byte is: 1 is the call's own object.
    depth: usize,
    place: Place,
    /// The string being read, if the next byte is inside one.
    string: Option<OpenString>,
    /// The last key read at the top level.
    key: Option<String>,
    /// The file's path, once its string has closed.
    path: Option<String>,
    /// The file's text has begun (its opening quote has come).
    text_began: bool,
    /// The newlines (`\n` escapes, not `\\n`) in the text so far.
    lines: usize,
}

/// Where the next byte is in the call's own object, between its tokens.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// Before the object's `{`, or in a nested value.
    #[default]
    Elsewhere,
    BeforeKey,
    BeforeColon,
    BeforeValue,
    AfterValue,
}

/// A string whose closing quote has not come yet: what it is, where its opening quote is, and
/// whether the byte before was an escaping backslash.
struct OpenString {
    role: Role,
    opened_at: usize,
    escaping: bool,
}

/// What a string at the top level is to the reader.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Key,
    Path,
    Text,
    Other,
}

impl InputSoFar {
    /// Reads one more fragment, byte by byte, from where the last one ended.
    fn read(&mut self, fragment: &str) {
        let starts_at = self.json.len();
        self.json.push_str(fragment);
        for (offset, byte) in fragment.bytes().enumerate() {
            self.read_byte(starts_at + offset, byte);
        }
    }

    fn read_byte(&mut self, at: usize, byte: u8) {
        if self.string.is_some() {
            return self.read_string_byte(at, byte);
        }
        match byte {
            b'"' => self.open_string(at),
            b'{' | b'[' => {
                self.depth += 1;
                if self.depth == 1 && byte == b'{' {
                    self.place = Place::BeforeKey;
                }
            }
            b'}' | b']' => {
                self.depth = self.depth.saturating_sub(1);
                if self.depth == 1 {
                    self.place = Place::AfterValue;
                }
            }
            b':' if self.depth == 1 => self.place = Place::BeforeValue,
            b',' if self.depth == 1 => self.place = Place::BeforeKey,
            _ => {}
        }
    }

    fn open_string(&mut self, at: usize) {
        let role = match (self.depth, self.place) {
            (1, Place::BeforeKey) => Role::Key,
            (1, Place::BeforeValue) => self.role_of_value(),
            _ => Role::Other,
        };
        if role == Role::Text {
            self.text_began = true;
        }
        self.string = Some(OpenString {
            role,
            opened_at: at,
            escaping: false,
        });
    }

    /// The first value under a path key is the path, the first under a text key the text.
    fn role_of_value(&self) -> Role {
        let key = self.key.as_deref().unwrap_or_default();
        if self.path.is_none() && PATH_KEYS.contains(&key) {
            Role::Path
        } else if !self.text_began && TEXT_KEYS.contains(&key) {
            Role::Text
        } else {
            Role::Other
        }
    }

    fn read_string_byte(&mut self, at: usize, byte: u8) {
        let Some(open) = self.string.as_mut() else {
            return;
        };
        match (open.escaping, byte) {
            (true, _) => {
                open.escaping = false;
                if open.role == Role::Text && byte == b'n' {
                    self.lines += 1;
                }
            }
            (false, b'\\') => open.escaping = true,
            (false, b'"') => self.close_string(at),
            _ => {}
        }
    }

    fn close_string(&mut self, at: usize) {
        let Some(open) = self.string.take() else {
            return;
        };
        let raw = &self.json[open.opened_at..=at];
        match open.role {
            Role::Key => {
                self.key = serde_json::from_str(raw).ok();
                self.place = Place::BeforeColon;
            }
            Role::Path => self.path = serde_json::from_str(raw).ok(),
            Role::Text | Role::Other => {}
        }
        if self.depth == 1 && open.role != Role::Key {
            self.place = Place::AfterValue;
        }
    }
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
    fn a_key_name_used_as_a_value_is_passed_over_and_an_escaped_quote_kept() {
        let lines = [
            start(0, "mcp__lackey__write_file"),
            fragment(
                0,
                "{\"meta\": {\"path\": \"no.txt\"}, \"why\": \"path\", \"path\": \"say \\\"hi\\\".txt\", \"text\": \"a\\n",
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
