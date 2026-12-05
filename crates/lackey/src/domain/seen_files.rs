//! What the agent has seen of each file, so that `write_file`, which replaces a file's whole
//! text, lands only over a text the agent has had in full (lackey bug #16: a resumed task that
//! had read 16 of a file's 161 lines wrote the word `PLACEHOLDER` over all of them).
//!
//! What counts as seeing a text whole, and nothing else:
//! - a `Read` of the main agent's that showed every line (kept for the run);
//! - the agent's own landed write (kept on the task's record, so it holds across a resume: the
//!   resumed session still has the call that wrote it);
//! - lackey's own lines in a file the agent had seen whole (a question placed under the
//!   instruction): the agent knows the text before and the lines lackey added.
//!
//! Text lackey hands over in a tool result (a refusal) or in a hook's context (the person's
//! diffs) does not count, because claude can cut a long one and the agent would not know; nor
//! does a subagent's `Read`, whose text the main agent never had. When claude compacts the
//! conversation, everything is forgotten: the summary no longer holds the texts.
//!
//! A file is seen whole while it holds any text the agent saw whole: a person's change that is
//! taken back (an answer typed under a question and sent) brings the credit back with the text.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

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
    /// The lines shown, as the agent read them: claude shows CRLF as LF and drops a leading
    /// byte-order mark, so texts are compared without either (`TextKey`).
    pub text: String,
    /// Whether claude cut the text at its token cap (`truncatedByTokenCap`): a one-line file
    /// cut that way still says it showed every line.
    #[serde(default)]
    pub cut: bool,
}

impl FileRead {
    /// The `Read` a hook's input reports, when the tool was the main agent's `Read` and its
    /// result names the lines it showed; `None` for any other tool or result (an image, a
    /// notebook, claude's "unchanged since last read"), and for a subagent's `Read`.
    ///
    /// claude's hook input names a subagent's call with `agent_id` (its own description, since
    /// at least 2.1.309: "Present only when the hook fires from within a subagent … Absent for
    /// the main thread"), and `agent_type` beside it; `agent_type` alone marks the main thread
    /// of a session started with `--agent`, which lackey never starts. Either field present
    /// gives `None`, so a call that might be a subagent's is never counted. An older claude
    /// that sends neither cannot be told apart: `lackey doctor` warns below
    /// `claude_version::MIN_CLAUDE_FOR_SUBAGENT_READS`.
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
            cut: file["truncatedByTokenCap"] == true,
        })
    }

    /// Whether the read showed every line of the file, from its first, uncut.
    pub fn covers(&self) -> ReadCovers {
        if self.start_line <= 1 && self.lines_shown >= self.total_lines && !self.cut {
            ReadCovers::WholeFile
        } else {
            ReadCovers::Part
        }
    }
}

/// A text as lackey keeps it to compare: the SHA-256 of the text with CRLF read as LF, a
/// leading byte-order mark and one final newline left out, as an editor or claude's `Read` may
/// show the same file. Kept as a key, not the text, so a task's record stays small.
///
/// Example: `"a\r\nb\r\n"` and `"a\nb"` have the same key; `"a\n"` and `"b\n"` do not.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TextKey(String);

impl TextKey {
    /// Its first 12 hex digits: enough to tell texts apart in a journal.
    ///
    /// Example: `3a7bd3e2360a`.
    pub fn short(&self) -> &str {
        &self.0[..12]
    }

    pub fn of(text: &str) -> TextKey {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let text = text.replace("\r\n", "\n");
        let text = text.strip_suffix('\n').unwrap_or(&text);
        let digest = Sha256::digest(text.as_bytes());
        TextKey(digest.iter().map(|byte| format!("{byte:02x}")).collect())
    }
}

/// The texts the agent wrote (or lackey wrote over what it had seen), by file: what a task's
/// record keeps, so a resumed run still has them.
pub type WrittenTexts = BTreeMap<String, BTreeSet<TextKey>>;

/// The texts of each file the agent has seen whole, by its path relative to the project root
/// with `/`.
///
/// Example: the agent reads `src/a.txt` whole while it holds `x`; the person types, and it holds
/// `y`; `seen("src/a.txt", "y")` is `WholeBeforeItChanged` until the agent reads it whole again,
/// and `Whole` again once the person takes the change back.
#[derive(Debug, Default)]
pub struct SeenFiles {
    read: HashMap<String, HashSet<TextKey>>,
    written: WrittenTexts,
}

impl SeenFiles {
    /// What a run starts with: the texts its task wrote in earlier runs, none read.
    pub fn with_written(written: WrittenTexts) -> SeenFiles {
        SeenFiles {
            read: HashMap::new(),
            written,
        }
    }

    /// A whole `Read` of the main agent's showed `text`.
    pub fn read_whole(&mut self, path: &str, text: &str) {
        self.read
            .entry(path.to_string())
            .or_default()
            .insert(TextKey::of(text));
    }

    /// The agent's own write landed as `text`.
    pub fn wrote(&mut self, path: &str, text: &str) {
        self.written
            .entry(path.to_string())
            .or_default()
            .insert(TextKey::of(text));
    }

    /// lackey changed the file from `before` to `after` with lines of its own: when the agent
    /// had seen `before` whole, it has seen `after` whole too, and that counts as written.
    pub fn changed_by_lackey(&mut self, path: &str, before: &str, after: &str) {
        if self.seen(path, before) == Seen::Whole {
            self.wrote(path, after);
        }
    }

    /// Whether the agent has seen all of the file as it holds `now`.
    pub fn seen(&self, path: &str, now: &str) -> Seen {
        let key = TextKey::of(now);
        let read = self.read.get(path);
        let written = self.written.get(path);
        if read.is_some_and(|keys| keys.contains(&key))
            || written.is_some_and(|keys| keys.contains(&key))
        {
            Seen::Whole
        } else if read.is_some() || written.is_some() {
            Seen::WholeBeforeItChanged
        } else {
            Seen::NotWhole
        }
    }

    /// The texts written, for the task's record.
    pub fn written(&self) -> &WrittenTexts {
        &self.written
    }

    /// claude compacted the conversation: the agent no longer has any of the texts.
    pub fn forget(&mut self) {
        *self = SeenFiles::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_seen_whole_at_the_texts_seen() {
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
    fn line_endings_a_byte_order_mark_and_a_final_newline_are_no_change() {
        let mut seen = SeenFiles::default();
        seen.read_whole("src/a.txt", "x\ny");
        assert_eq!(seen.seen("src/a.txt", "\u{feff}x\r\ny\r\n"), Seen::Whole);
    }

    #[test]
    fn lackeys_lines_over_a_text_seen_whole_are_seen_and_written() {
        let mut seen = SeenFiles::default();
        seen.changed_by_lackey("src/a.txt", "x", "x\n# lackey asks: y?");
        assert_eq!(
            seen.seen("src/a.txt", "x\n# lackey asks: y?"),
            Seen::NotWhole
        );
        seen.read_whole("src/a.txt", "x");
        seen.changed_by_lackey("src/a.txt", "x", "x\n# lackey asks: y?");
        assert!(seen.written()["src/a.txt"].contains(&TextKey::of("x\n# lackey asks: y?")));
    }

    #[test]
    fn a_compaction_forgets_everything() {
        let mut seen = SeenFiles::with_written(WrittenTexts::new());
        seen.wrote("src/a.txt", "x");
        seen.forget();
        assert_eq!(seen.seen("src/a.txt", "x"), Seen::NotWhole);
        assert!(seen.written().is_empty());
    }
}
