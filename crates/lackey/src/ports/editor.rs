//! The editor seam: what a medium needs of the person's editor. The language server implements
//! it over the protocol; the command line over the disk and the terminal; tests record.

use std::path::Path;
use std::time::Duration;

use crate::domain::edits_text::FileEdit;
use crate::domain::file_now::{Difference, FileNow};
use crate::domain::mediums::MarkSeverity;
use crate::domain::placement::{QuestionOptions, ReplyKind, ReplyPlace};
use crate::domain::prompt::WritesLand;
use crate::domain::status::TaskProgress;
use crate::domain::task::{OpenQuestion, TaskRecord};

/// What became of a `write_file` (or an `edit_file`, which lands as one).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Written {
    /// It landed in the editor as one undoable change. `before` is the file's text before
    /// (none for a new file), so the task can be undone; `after` is the text that landed, which
    /// an editor may give its own line endings or keep a question of the task's in.
    Landed {
        before: Option<String>,
        after: String,
    },
    /// The file moved on since the agent last looked (the person edited it, or its unsaved text
    /// is not what the agent read): nothing landed; this is its text now.
    MovedOn { now: String },
    /// It could not land; why, in a sentence for the agent.
    Refused(String),
}

/// What a write finds when the file is not as the medium found it (`expected`), or is not text
/// (`FileNow::differs_from`): `None` when it may land. A changed text is moved on; a file gone
/// since, or one that cannot be read as text, is refused, never written over as if new.
pub fn not_as_expected(now: &FileNow, expected: &FileNow) -> Option<Written> {
    now.differs_from(expected).map(|difference| match difference {
        Difference::Changed(now) => Written::MovedOn { now },
        Difference::Gone => Written::Refused("the file was deleted since you last looked".into()),
        Difference::NotText(why) => Written::Refused(format!(
            "lackey changes only files it can read as UTF-8 text, and it cannot read this one ({why})"
        )),
    })
}

/// The person's answer to a question of the agent's, within the wait.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// What they answered: an option, or their own words.
    Answered(String),
    /// No answer within the wait: the question stays where it is, and an answer that comes
    /// later resumes the task.
    NotYet,
    /// The person dismissed the question: there is no answer to wait for.
    Dismissed,
}

/// A permission question about a command: picked from a list where the editor has a picker,
/// else as choices on the instruction's line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionAsk {
    pub question: String,
    pub options: Vec<String>,
    /// The instruction's file, relative to the root, and its line from 1.
    pub file: String,
    pub line: u32,
    /// What an editor that cannot ask takes: the no.
    pub default: Option<String>,
}

/// A reply of a task's for the person: a `note`, or its final text.
#[derive(Debug, Clone, Copy)]
pub struct TaskReply<'a> {
    /// The task, for where it was asked (its file and line) and its note.
    pub task: &'a TaskRecord,
    /// The reply's title: a note's own, or the task's.
    pub title: &'a str,
    pub text: &'a str,
    pub kind: ReplyKind,
    /// For a question, the answers it offers (none for an open question).
    pub options: Option<&'a QuestionOptions>,
}

/// One entry of a task's journal: its heading (`said`, `step done`, `tool`) and what it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEntry {
    pub heading: String,
    pub text: String,
}

/// What a medium needs of the editor. Every call is made from a task's threads; one that waits
/// on the person (`ask`, `write_file`) blocks only the calling thread.
pub trait Editor: Send + Sync {
    /// Where `write_file` lands, so the agent is told: an editor's buffer unless the editor
    /// says otherwise.
    fn writes_land(&self) -> WritesLand {
        WritesLand::InTheEditor
    }
    /// A short message, once.
    fn notify(&self, text: &str);
    /// A line in the margin of a file (relative to the root), with hover text. A mark lives
    /// until the task's next mark on that line or the task ends.
    fn mark(&self, task: &str, file: &Path, line: u32, text: &str, severity: MarkSeverity);
    /// Grey lines under a line, not in the buffer.
    fn ghost(&self, file: &Path, line: u32, lines: &[String]);
    /// A file's whole new text, landed in the editor only while the file is still `expected`,
    /// as the medium found it when it decided to write (`not_as_expected` says what else
    /// happens); the task's last look at it becomes this text. A file that is not UTF-8 text is
    /// never written.
    fn write_file(&self, task: &str, file: &Path, text: &str, expected: &FileNow) -> Written;
    /// A file as the person has it now: the editor's buffer when it holds the file, else the
    /// disk's; absent, or there but not readable as text, told apart.
    fn file_now(&self, file: &Path) -> FileNow;
    /// Whether the editor holds the file with changes not saved to the disk, so a `Read` (which
    /// shows the disk) cannot show the agent its text. An editor that writes to the disk has
    /// none.
    fn holds_unsaved(&self, _file: &Path) -> bool {
        false
    }
    /// A reply for the person, placed where the editor can: under the instruction, or in the
    /// task's note opened beside the code; where it went.
    fn reply(&self, reply: &TaskReply) -> sorcerer_core::Result<ReplyPlace>;
    /// A question of the agent's, already placed by [`Editor::reply`], put to the person: its
    /// marks and its actions, a message, and the wait for an answer, at most `wait`. A wait of
    /// zero puts the question up and returns `NotYet` at once (a task's last words that ask).
    /// Unanswered, the question stays up after the wait.
    fn ask(&self, task: &TaskRecord, question: &OpenQuestion, wait: Duration) -> Asked;
    /// A command's permission question; the option picked, or `None` when no answer came within
    /// `wait`.
    fn ask_permission(&self, task: &str, ask: &PermissionAsk, wait: Duration) -> Option<String>;
    /// The person's edits in open files since the task last looked; the look moves to now.
    fn edits_since_look(&self, task: &str) -> Vec<FileEdit>;
    /// What the task does now: at the end of its line and in the status line.
    fn progress(&self, task: &str, progress: &TaskProgress);
    /// An entry went into the task's journal (the agent said something, ticked a step, called a
    /// tool). The journal file is written already; an editor that shows the journal live takes
    /// the entry here.
    fn journal_entry(&self, _task: &str, _entry: &JournalEntry) {}
    /// How many of the files the task changed the editor holds unsaved: lackey never saves, so
    /// the done message says. An editor that writes to the disk has none.
    fn files_not_saved(&self, _task: &TaskRecord) -> usize {
        0
    }
    /// The files the task changed that the editor holds unsaved, relative with `/`: a resumed
    /// task is told them, since its `Read` shows their old text on the disk.
    fn files_not_saved_named(&self, _task: &TaskRecord) -> Vec<String> {
        Vec::new()
    }
    /// The task ended: its done message, its marks on the files it changed, the status line
    /// ended.
    fn finished(&self, task: &TaskRecord, done_text: &str);
}
