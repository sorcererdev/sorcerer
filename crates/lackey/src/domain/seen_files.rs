//! What the agent has seen of each file in a run, so that `write_file`, which replaces a file's
//! whole text, lands only over a text the agent has had in full (lackey bug #16: a resumed task
//! that had read 16 of a file's 161 lines wrote the word `PLACEHOLDER` over all of them).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::domain::edits_text::FileEdit;

/// Whether the agent has a file's whole text, as the file stands now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    Whole,
    /// The agent saw the whole file, but it has changed since in a way the agent was not told.
    WholeBeforeItChanged,
    NotWhole,
}

/// One `Read` of the agent's, as its `PostToolUse` hook reports it: the file, which of its
/// lines the agent was shown, and their text.
///
/// Example: `Read` with `offset: 112, limit: 16` of a 161-line file is `start_line: 112,
/// lines_shown: 16, total_lines: 161`, which is not the whole file.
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
    /// The `Read` a hook's input reports, when the tool was `Read` and its result names the
    /// lines it showed; `None` for any other tool or result (an image, a notebook).
    ///
    /// Example: `{"tool_name": "Read", "tool_response": {"type": "text", "file": {"filePath":
    /// "/p/a.txt", "content": "…", "startLine": 1, "numLines": 40, "totalLines": 40}}}` is the
    /// whole of `/p/a.txt`.
    pub fn of_hook_input(input: &Value) -> Option<FileRead> {
        if input["tool_name"] != "Read" {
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
    pub fn seen(&self) -> Seen {
        if self.start_line <= 1 && self.lines_shown >= self.total_lines {
            Seen::Whole
        } else {
            Seen::NotWhole
        }
    }
}

/// The text of each file the agent has seen whole in this run, by its path relative to the
/// project root with `/`. A file is seen whole at one text: once the file holds another text the
/// agent was not told of, it is no longer seen whole.
///
/// Example: the agent reads `src/a.txt` whole while it holds `x`; the person types, and it holds
/// `y`; `seen("src/a.txt", "y")` is `WholeBeforeItChanged` until the agent is told the person's
/// edit, or lackey hands it `y` in a refusal. Texts that differ only in their line endings or a
/// final newline are the same text (`same_text`).
#[derive(Debug, Default)]
pub struct SeenFiles {
    texts: HashMap<String, String>,
}

impl SeenFiles {
    /// The agent has seen all of `text`, the file's text now: it read it whole, wrote it, or
    /// was handed it in a refusal.
    pub fn saw_whole(&mut self, path: &str, text: &str) {
        self.texts.insert(path.to_string(), text.to_string());
    }

    /// Whether the agent has seen all of the file as it holds `now`.
    pub fn seen(&self, path: &str, now: &str) -> Seen {
        match self.texts.get(path) {
            Some(text) if same_text(text, now) => Seen::Whole,
            Some(_) => Seen::WholeBeforeItChanged,
            None => Seen::NotWhole,
        }
    }

    /// The agent was told the person's edit as a diff: a file it had seen whole at the text the
    /// edit starts from is seen whole at the text the edit ends with.
    pub fn told(&mut self, edit: &FileEdit) {
        if let Some(text) = self.texts.get_mut(&edit.path)
            && same_text(text, &edit.before)
        {
            text.clone_from(&edit.after);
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

    fn edit(before: &str, after: &str) -> FileEdit {
        FileEdit {
            path: "src/a.txt".into(),
            before: before.into(),
            after: after.into(),
        }
    }

    #[test]
    fn a_file_is_seen_whole_at_one_text() {
        let mut seen = SeenFiles::default();
        assert_eq!(seen.seen("src/a.txt", "x"), Seen::NotWhole);
        seen.saw_whole("src/a.txt", "x");
        assert_eq!(seen.seen("src/a.txt", "x"), Seen::Whole);
        assert_eq!(seen.seen("src/a.txt", "y"), Seen::WholeBeforeItChanged);
    }

    #[test]
    fn an_edit_the_agent_was_told_moves_what_it_has_seen() {
        let mut seen = SeenFiles::default();
        seen.saw_whole("src/a.txt", "x");
        seen.told(&edit("x", "y"));
        assert_eq!(seen.seen("src/a.txt", "y"), Seen::Whole);
        // an edit from a text the agent had not seen gives it nothing
        seen.told(&edit("q", "z"));
        assert_eq!(seen.seen("src/a.txt", "z"), Seen::WholeBeforeItChanged);
    }

    #[test]
    fn line_endings_and_a_final_newline_are_no_change() {
        let mut seen = SeenFiles::default();
        seen.saw_whole("src/a.txt", "x\r\ny\r\n");
        assert_eq!(seen.seen("src/a.txt", "x\ny"), Seen::Whole);
    }

    #[test]
    fn an_edit_of_a_file_never_seen_whole_counts_for_nothing() {
        let mut seen = SeenFiles::default();
        seen.told(&edit("x", "y"));
        assert_eq!(seen.seen("src/a.txt", "y"), Seen::NotWhole);
    }
}
