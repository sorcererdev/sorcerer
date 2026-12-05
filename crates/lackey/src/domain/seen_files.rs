//! What the agent has seen of each file in a run, so that `write_file`, which replaces a file's
//! whole text, lands only over a text the agent has had in full (lackey bug #16: a resumed task
//! that had read 16 of a file's 161 lines wrote the word `PLACEHOLDER` over all of them).
//!
//! Two things count as seeing a file whole, and nothing else: a `Read` of the main agent that
//! showed every line, and the agent's own write. Text lackey hands over in a tool result (a
//! refusal) or in a hook's context (the person's diffs) does not count, because claude can cut a
//! long one and the agent would not know; nor does a subagent's `Read`, whose text the main agent
//! never had.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Whether the agent has a file's whole text, as the file stands now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    Whole,
    /// The agent saw the whole file, but it holds another text now.
    WholeBeforeItChanged,
    NotWhole,
}

/// How much of a file one `Read` showed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadCovers {
    WholeFile,
    Part,
}

/// One `Read` of the main agent's, as its `PostToolUse` hook reports it: the file, which of its
/// lines the agent was shown, and their text.
///
/// Example: `Read` with `offset: 112, limit: 16` of a 161-line file is `start_line: 112,
/// lines_shown: 16, total_lines: 161`, which is a part of the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRead {
    /// The file as the tool names it: claude gives the full path, a test may give one relative
    /// to the project root.
    pub path: String,
    /// The first line shown, counting from 1.
    pub start_line: u64,
    pub lines_shown: u64,
    pub total_lines: u64,
    /// The lines shown, as the agent read them: for a whole read, the file's text then, which a
    /// session file shows is the file byte for byte.
    pub text: String,
}

impl FileRead {
    /// The `Read` a hook's input reports, when the tool was the main agent's `Read` and its
    /// result names the lines it showed; `None` for any other tool or result (an image, a
    /// notebook), and for a subagent's `Read`.
    ///
    /// claude's hook input names a subagent's call with `agent_id` (its own description: "Present
    /// only when the hook fires from within a subagent … Absent for the main thread"), and
    /// `agent_type` beside it; `agent_type` alone marks the main thread of a session started
    /// with `--agent`, which lackey never starts. Either field present gives `None`, so a call
    /// that might be a subagent's is never counted.
    ///
    /// Example: `{"tool_name": "Read", "tool_response": {"type": "text", "file": {"filePath":
    /// "/p/a.txt", "content": "…", "startLine": 1, "numLines": 40, "totalLines": 40}}}` is the
    /// whole of `/p/a.txt`; the same with `"agent_id": "a1b2"` is `None`.
    pub fn of_hook_input(input: &Value) -> Option<FileRead> {
        let from_a_subagent = input.get("agent_id").is_some() || input.get("agent_type").is_some();
        if input["tool_name"] != "Read" || from_a_subagent {
            return None;
        }
        let file = &input["tool_response"]["file"];
        let path = file["filePath"]
            .as_str()
            .or_else(|| input["tool_input"]["file_path"].as_str())?;
        Some(FileRead {
            path: path.to_string(),
            start_line: file["startLine"].as_u64()?,
            lines_shown: file["numLines"].as_u64()?,
            total_lines: file["totalLines"].as_u64()?,
            text: file["content"].as_str()?.to_string(),
        })
    }

    /// Whether the read showed every line of the file: from its first, and all of them.
    pub fn covers(&self) -> ReadCovers {
        if self.start_line <= 1 && self.lines_shown >= self.total_lines {
            ReadCovers::WholeFile
        } else {
            ReadCovers::Part
        }
    }
}

/// The texts of each file the agent has seen whole in this run, by its path relative to the
/// project root with `/`: the last it read whole and the last it wrote. The file is seen whole
/// while it holds one of them.
///
/// Example: the agent reads `src/a.txt` whole while it holds `x`; the person types, and it holds
/// `y`; `seen("src/a.txt", "y")` is `WholeBeforeItChanged` until the agent reads it whole again.
/// Texts that differ only in their line endings or a final newline are the same text
/// (`same_text`).
#[derive(Debug, Default)]
pub struct SeenFiles {
    files: HashMap<String, SeenTexts>,
}

/// What the agent has had of one file: the text its last whole `Read` showed, and the text it
/// last wrote. Both are kept: in the editor a write stays unsaved, so a `Read` after it shows
/// the disk's older text, and the agent still knows the buffer's.
#[derive(Debug, Default)]
struct SeenTexts {
    read: Option<String>,
    written: Option<String>,
}

impl SeenTexts {
    fn holds(&self, now: &str) -> bool {
        [&self.read, &self.written]
            .into_iter()
            .flatten()
            .any(|text| same_text(text, now))
    }
}

impl SeenFiles {
    /// A whole `Read` of the main agent's showed `text`.
    pub fn read_whole(&mut self, path: &str, text: &str) {
        self.files.entry(path.to_string()).or_default().read = Some(text.to_string());
    }

    /// The agent's own write landed as `text`.
    pub fn wrote(&mut self, path: &str, text: &str) {
        self.files.entry(path.to_string()).or_default().written = Some(text.to_string());
    }

    /// Whether the agent has seen all of the file as it holds `now`.
    pub fn seen(&self, path: &str, now: &str) -> Seen {
        match self.files.get(path) {
            Some(texts) if texts.holds(now) => Seen::Whole,
            Some(_) => Seen::WholeBeforeItChanged,
            None => Seen::NotWhole,
        }
    }
}

/// Whether two texts of a file are the same to the agent: an editor reports a file with its own
/// final newline (Neovim's `eol`) and may turn CRLF into LF, which is no change to its text.
///
/// Example: `"a\r\nb"` and `"a\nb\n"` are the same text; `"a\n"` and `"b\n"` are not.
fn same_text(one: &str, other: &str) -> bool {
    let plain = |text: &str| {
        let text = text.replace("\r\n", "\n");
        text.strip_suffix('\n').map(String::from).unwrap_or(text)
    };
    one == other || plain(one) == plain(other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_seen_whole_at_the_text_read() {
        let mut seen = SeenFiles::default();
        assert_eq!(seen.seen("src/a.txt", "x"), Seen::NotWhole);
        seen.read_whole("src/a.txt", "x");
        assert_eq!(seen.seen("src/a.txt", "x"), Seen::Whole);
        assert_eq!(seen.seen("src/a.txt", "y"), Seen::WholeBeforeItChanged);
    }

    #[test]
    fn a_read_of_the_disk_after_an_unsaved_write_keeps_the_written_text_seen() {
        let mut seen = SeenFiles::default();
        seen.wrote("src/a.txt", "new");
        seen.read_whole("src/a.txt", "old");
        assert_eq!(seen.seen("src/a.txt", "new"), Seen::Whole);
        assert_eq!(seen.seen("src/a.txt", "old"), Seen::Whole);
        assert_eq!(seen.seen("src/a.txt", "other"), Seen::WholeBeforeItChanged);
    }

    #[test]
    fn line_endings_and_a_final_newline_are_no_change() {
        let mut seen = SeenFiles::default();
        seen.read_whole("src/a.txt", "x\r\ny\r\n");
        assert_eq!(seen.seen("src/a.txt", "x\ny"), Seen::Whole);
    }
}
