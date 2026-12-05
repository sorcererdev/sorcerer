//! An editor that keeps buffers in memory, records what the mediums show, and answers questions
//! from a queue. `person_edits` plays the person typing while a task runs.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use lackey::adapters::disk_editor::file_on_disk;
use lackey::domain::edits_text::FileEdit;
use lackey::domain::file_now::FileNow;
use lackey::domain::mediums::MarkSeverity;
use lackey::domain::placement::ReplyPlace;
use lackey::domain::status::{TaskProgress, status_text};
use lackey::domain::task::{OpenQuestion, TaskRecord};
use lackey::ports::editor::{
    Asked, Editor, JournalEntry, PermissionAsk, TaskReply, Written, not_as_expected,
};
use sorcerer_core::domain::paths::forward_slashes;

#[derive(Default)]
pub struct RecordingEditor {
    pub root: PathBuf,
    /// The open buffers' text, by path relative to the root.
    pub buffers: Mutex<HashMap<PathBuf, String>>,
    looks: Mutex<HashMap<(String, PathBuf), String>>,
    /// Everything shown, as `notify: …`, `mark: file:line …`, `ghost: …`, `note: …`.
    pub shown: Mutex<Vec<String>>,
    /// The permission questions asked, in order.
    pub asked: Mutex<Vec<PermissionAsk>>,
    /// The agent's questions put to the person, in order.
    pub questions: Mutex<Vec<OpenQuestion>>,
    answers: Mutex<VecDeque<String>>,
    pub progress: Mutex<Vec<String>>,
    /// Each journal entry the editor was told of, as `heading: text`.
    pub journal_entries: Mutex<Vec<String>>,
    pub finished: Mutex<Vec<(TaskRecord, String)>>,
}

impl RecordingEditor {
    pub fn at(root: &Path) -> RecordingEditor {
        RecordingEditor {
            root: root.to_path_buf(),
            ..RecordingEditor::default()
        }
    }

    /// The answers the person will give within the wait (to a question or a permission), in
    /// order; after them, no answer.
    pub fn answering(self, answers: &[&str]) -> RecordingEditor {
        *self.answers.lock().unwrap() = answers.iter().map(|answer| answer.to_string()).collect();
        self
    }

    /// The person opens a file with this text, or types it.
    pub fn person_edits(&self, path: &str, text: &str) {
        self.buffers
            .lock()
            .unwrap()
            .insert(PathBuf::from(path), text.to_string());
    }

    pub fn buffer(&self, path: &str) -> Option<String> {
        self.buffers.lock().unwrap().get(Path::new(path)).cloned()
    }

    pub fn shown(&self) -> Vec<String> {
        self.shown.lock().unwrap().clone()
    }

    fn show(&self, line: String) {
        self.shown.lock().unwrap().push(line);
    }
}

impl Editor for RecordingEditor {
    fn notify(&self, text: &str) {
        self.show(format!("notify: {text}"));
    }

    fn mark(&self, _task: &str, file: &Path, line: u32, text: &str, _severity: MarkSeverity) {
        self.show(format!("mark: {}:{line} {text}", forward_slashes(file)));
    }

    fn ghost(&self, file: &Path, line: u32, lines: &[String]) {
        self.show(format!(
            "ghost: {}:{line} {}",
            forward_slashes(file),
            lines.join("|")
        ));
    }

    fn write_file(&self, task: &str, file: &Path, text: &str, expected: &FileNow) -> Written {
        let now = self.file_now(file);
        if let Some(refused) = not_as_expected(&now, expected) {
            return refused;
        }
        let now = now.text().map(String::from);
        let key = (task.to_string(), file.to_path_buf());
        let mut looks = self.looks.lock().unwrap();
        if let (Some(looked), Some(now)) = (looks.get(&key), &now)
            && looked != now
        {
            return Written::MovedOn { now: now.clone() };
        }
        looks.insert(key, text.to_string());
        self.buffers
            .lock()
            .unwrap()
            .insert(file.to_path_buf(), text.to_string());
        Written::Landed {
            before: now,
            after: text.to_string(),
        }
    }

    /// A buffer the person or a task typed in that is not the disk's text.
    fn holds_unsaved(&self, file: &Path) -> bool {
        let disk = std::fs::read_to_string(self.root.join(file)).ok();
        self.buffers
            .lock()
            .unwrap()
            .get(file)
            .is_some_and(|buffer| Some(buffer) != disk.as_ref())
    }

    fn file_now(&self, file: &Path) -> FileNow {
        match self.buffers.lock().unwrap().get(file) {
            Some(text) => FileNow::Text(text.clone()),
            None => file_on_disk(&self.root.join(file)),
        }
    }

    fn reply(&self, reply: &TaskReply) -> sorcerer_core::Result<ReplyPlace> {
        self.show(format!(
            "reply ({}): {}: {}",
            reply.kind.word(),
            reply.title,
            reply.text
        ));
        Ok(ReplyPlace::Note {
            path: format!(".sorcerer/notes/{}-note.md", reply.task.id),
        })
    }

    fn ask(&self, _task: &TaskRecord, question: &OpenQuestion, wait: Duration) -> Asked {
        self.questions.lock().unwrap().push(question.clone());
        if wait.is_zero() {
            return Asked::NotYet;
        }
        self.answers
            .lock()
            .unwrap()
            .pop_front()
            .map_or(Asked::NotYet, Asked::Answered)
    }

    fn ask_permission(&self, _task: &str, ask: &PermissionAsk, _wait: Duration) -> Option<String> {
        self.asked.lock().unwrap().push(ask.clone());
        self.answers.lock().unwrap().pop_front()
    }

    fn edits_since_look(&self, task: &str) -> Vec<FileEdit> {
        let buffers = self.buffers.lock().unwrap().clone();
        let mut looks = self.looks.lock().unwrap();
        looks
            .iter_mut()
            .filter(|((owner, _), _)| owner == task)
            .filter_map(|((_, path), looked)| {
                let now = buffers.get(path)?.clone();
                (now != *looked).then(|| FileEdit {
                    path: forward_slashes(path),
                    before: std::mem::replace(looked, now.clone()),
                    after: now,
                })
            })
            .collect()
    }

    fn progress(&self, _task: &str, progress: &TaskProgress) {
        self.progress.lock().unwrap().push(status_text(progress));
    }

    fn journal_entry(&self, _task: &str, entry: &JournalEntry) {
        self.journal_entries
            .lock()
            .unwrap()
            .push(format!("{}: {}", entry.heading, entry.text));
    }

    /// The task's files whose buffer is not the disk's text.
    fn files_not_saved_named(&self, task: &TaskRecord) -> Vec<String> {
        let buffers = self.buffers.lock().unwrap();
        task.files
            .iter()
            .filter(|file| {
                let disk = std::fs::read_to_string(self.root.join(&file.path)).ok();
                buffers
                    .get(Path::new(&file.path))
                    .is_some_and(|held| Some(held) != disk.as_ref())
            })
            .map(|file| file.path.clone())
            .collect()
    }

    fn finished(&self, task: &TaskRecord, done_text: &str) {
        self.finished
            .lock()
            .unwrap()
            .push((task.clone(), done_text.to_string()));
    }
}
