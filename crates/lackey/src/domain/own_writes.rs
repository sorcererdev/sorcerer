//! The one case where `write_file` may replace an existing file: the file still holds the text
//! the task itself wrote there last (lackey bug #16: a resumed task that had read 16 of a
//! file's 161 lines wrote the word `PLACEHOLDER` over all of them). Every other existing file
//! is changed with `edit_file`, which needs no whole text.
//!
//! What a read shows the agent is not trusted: claude can cut a long result, a subagent's read
//! never reaches the agent, and claude clears old tool results without a word. The agent's own
//! write is in its conversation as the call that made it, until claude compacts the
//! conversation, which forgets them all.
//!
//! A task's last writes are kept on its record (`TaskRecord::written_texts`), so a resumed run,
//! whose session still holds the calls, may write over them again.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Whether a file holds the text the task last wrote there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnWrite {
    /// It does: the agent has all of it.
    Holds,
    /// The task wrote it, and it holds another text now (the person's edit).
    ChangedSince,
    /// The task never wrote it (or claude has compacted the conversation since).
    None,
}

/// A text as lackey keeps it to compare: the SHA-256 of the text with CRLF read as LF, a
/// leading byte-order mark and one final newline left out, as an editor may show the same
/// file. Kept as a key, not the text, so a task's record and its journal stay small.
///
/// Example: `"a\r\nb\r\n"` and `"a\nb"` have the same key; `"a\n"` and `"b\n"` do not.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TextKey(String);

impl TextKey {
    pub fn of(text: &str) -> TextKey {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let text = text.replace("\r\n", "\n");
        let text = text.strip_suffix('\n').unwrap_or(&text);
        let digest = Sha256::digest(text.as_bytes());
        TextKey(digest.iter().map(|byte| format!("{byte:02x}")).collect())
    }

    /// Its first 12 hex digits: enough to tell texts apart in a journal.
    ///
    /// Example: `3a7bd3e2360a`.
    pub fn short(&self) -> &str {
        &self.0[..12]
    }
}

/// The text each file holds from the task's last write to it, by path relative to the root
/// with `/`: what a task's record keeps.
pub type WrittenTexts = BTreeMap<String, TextKey>;

/// The task's last writes, and the rule over them.
///
/// Example: the task writes `x` to `src/a.txt`: `holds("src/a.txt", "x")` is `Holds`; the person
/// types and the file holds `y`: `ChangedSince`; the person takes it back: `Holds` again.
#[derive(Debug, Default)]
pub struct OwnWrites {
    last: WrittenTexts,
}

impl OwnWrites {
    /// What a run starts with: the task's last writes in its earlier runs.
    pub fn of_the_record(last: WrittenTexts) -> OwnWrites {
        OwnWrites { last }
    }

    /// The task's write landed as `text`.
    pub fn wrote(&mut self, path: &str, text: &str) {
        self.last.insert(path.to_string(), TextKey::of(text));
    }

    /// lackey changed the file from `before` to `after` with lines of its own (a question placed
    /// under the instruction): when `before` was the task's last write, the agent knows `after`
    /// too, and it counts as the last write.
    pub fn changed_by_lackey(&mut self, path: &str, before: &str, after: &str) {
        if self.holds(path, before) == OwnWrite::Holds {
            self.wrote(path, after);
        }
    }

    /// Whether the file, holding `now`, holds the task's last write.
    pub fn holds(&self, path: &str, now: &str) -> OwnWrite {
        match self.last.get(path) {
            Some(key) if *key == TextKey::of(now) => OwnWrite::Holds,
            Some(_) => OwnWrite::ChangedSince,
            None => OwnWrite::None,
        }
    }

    /// The last writes, for the task's record.
    pub fn last(&self) -> &WrittenTexts {
        &self.last
    }

    /// claude compacted the conversation: the agent no longer has the texts it wrote.
    pub fn forget(&mut self) {
        self.last.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_holds_the_last_write_until_it_changes() {
        let mut writes = OwnWrites::default();
        assert_eq!(writes.holds("src/a.txt", "x"), OwnWrite::None);
        writes.wrote("src/a.txt", "x");
        assert_eq!(writes.holds("src/a.txt", "x"), OwnWrite::Holds);
        assert_eq!(writes.holds("src/a.txt", "y"), OwnWrite::ChangedSince);
        writes.wrote("src/a.txt", "y");
        assert_eq!(writes.holds("src/a.txt", "x"), OwnWrite::ChangedSince);
    }

    #[test]
    fn line_endings_a_byte_order_mark_and_a_final_newline_are_no_change() {
        let mut writes = OwnWrites::default();
        writes.wrote("src/a.txt", "x\ny");
        assert_eq!(
            writes.holds("src/a.txt", "\u{feff}x\r\ny\r\n"),
            OwnWrite::Holds
        );
    }

    #[test]
    fn lackeys_lines_over_the_last_write_count_as_it() {
        let mut writes = OwnWrites::default();
        writes.changed_by_lackey("src/a.txt", "x", "x\n# lackey asks: y?");
        assert_eq!(
            writes.holds("src/a.txt", "x\n# lackey asks: y?"),
            OwnWrite::None
        );
        writes.wrote("src/a.txt", "x");
        writes.changed_by_lackey("src/a.txt", "x", "x\n# lackey asks: y?");
        assert_eq!(
            writes.holds("src/a.txt", "x\n# lackey asks: y?"),
            OwnWrite::Holds
        );
    }

    #[test]
    fn a_compaction_forgets_the_writes() {
        let mut writes = OwnWrites::of_the_record(WrittenTexts::new());
        writes.wrote("src/a.txt", "x");
        writes.forget();
        assert_eq!(writes.holds("src/a.txt", "x"), OwnWrite::None);
        assert!(writes.last().is_empty());
    }
}
