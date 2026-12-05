//! The `Editor` port over the protocol: what a task's mediums become in the person's editor.
//! Every call comes from a task's thread (the follow loop, or a helper's loopback thread) and
//! may wait there; the main loop never waits.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use lsp_types::MessageType;
use serde_json::json;
use sorcerer_core::domain::fences::Fences;
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_lsp::landing::{
    FileChange, NewFiles, OpenDocument, Snapshot, moved_on, workspace_edit,
};
use sorcerer_lsp::line_edits::{first_changed_line, in_base_line_endings, line_edits, same_text};
use sorcerer_lsp::uri_of;

use crate::domain::edits_text::FileEdit;
use crate::domain::mediums::MarkSeverity;
use crate::domain::placement::ReplyPlace;
use crate::domain::status::{TaskProgress, home_text, status_text};
use crate::domain::task::{OpenQuestion, TaskRecord, TaskState};
use crate::ports::editor::{Asked, Editor, JournalEntry, PermissionAsk, TaskReply, Written};

use super::server_state::{SaidMark, Server, lock};
use super::tasks::ShownFile;
use crate::domain::task_view::FileSaved;

/// How long the server waits for the editor to answer an edit, and then to report its text.
pub(super) const APPLIED_WITHIN: Duration = Duration::from_secs(10);
const REPORTED_WITHIN: Duration = Duration::from_secs(3);

/// The editor, as a task's mediums see it.
pub(super) struct LspEditor {
    pub server: Weak<Server>,
}

impl LspEditor {
    fn server(&self) -> Option<Arc<Server>> {
        self.server.upgrade()
    }
}

impl Editor for LspEditor {
    fn notify(&self, text: &str) {
        if let Some(server) = self.server() {
            server.client.say(MessageType::INFO, text);
        }
    }

    fn mark(&self, task: &str, file: &Path, line: u32, text: &str, severity: MarkSeverity) {
        let Some(server) = self.server() else { return };
        let path = server.editor_path(file);
        let said = SaidMark {
            task: task.to_string(),
            line,
            text: text.to_string(),
            severity,
        };
        {
            let mut marks = lock(&server.said);
            let marks = marks.entry(path.clone()).or_default();
            marks.retain(|known| !(known.task == task && known.line == line));
            marks.push(said);
        }
        server.publish(&path);
    }

    fn ghost(&self, file: &Path, line: u32, lines: &[String]) {
        let Some(server) = self.server() else { return };
        let path = server.editor_path(file);
        let params =
            json!({ "uri": uri_of(&path), "line": line.saturating_sub(1), "lines": lines });
        if !server.client.notify_sorcerer("sorcerer/ghost", params) {
            let said = format!(
                "lackey suggests at {}:{line}: {}",
                forward_slashes(file),
                lines.join(" / ")
            );
            server.client.say(MessageType::INFO, &said);
        }
    }

    fn write_file(&self, task: &str, file: &Path, text: &str) -> Written {
        let Some(server) = self.server() else {
            return Written::Refused("the editor's server has stopped".into());
        };
        let written = server.write_for_task(task, file, text);
        if matches!(written, Written::Landed { .. }) {
            server.task_changed(task);
        }
        written
    }

    fn task_handed_text(&self, task: &str, file: &Path, text: &str) {
        if let Some(server) = self.server() {
            server.task_handed_text(task, file, text);
        }
    }

    fn text_now(&self, file: &Path) -> Option<String> {
        let server = self.server()?;
        server.text_held(&server.editor_path(file))
    }

    /// The reply placed by Jev (`Server::place_task_reply`), so it lands with no keypress.
    fn reply(&self, reply: &TaskReply) -> sorcerer_core::Result<ReplyPlace> {
        let server = self.server().ok_or_else(stopped_error)?;
        server.place_task_reply(reply).ok_or_else(stopped_error)
    }

    fn ask(&self, task: &TaskRecord, question: &OpenQuestion, wait: Duration) -> Asked {
        match self.server() {
            Some(server) => server.ask_question(task, question, wait),
            None => Asked::NotYet,
        }
    }

    fn ask_permission(&self, task: &str, ask: &PermissionAsk, wait: Duration) -> Option<String> {
        self.server()?.ask_permission(task, ask, wait)
    }

    fn edits_since_look(&self, task: &str) -> Vec<FileEdit> {
        match self.server() {
            Some(server) => server.edits_since_task_looked(task),
            None => Vec::new(),
        }
    }

    /// What the task does now: at the end of its line (`⟳ lackey: 5 of 16 · reading README.md ·
    /// $0.61 · 4m12s`) and in the status line, with the title. Nothing once the task has
    /// ended: a helper's request on another thread can report after the end, and its status
    /// line would never be ended.
    fn progress(&self, task: &str, now: &TaskProgress) {
        let Some(server) = self.server() else { return };
        // held while the line is looked for: `task_finished` ends the line, then the status line
        let mut progress = lock(&server.progress);
        if !server.work_says(task, &format!("\u{27f3} lackey: {}", home_text(now))) {
            return;
        }
        let status = status_text(now);
        match progress.get(task) {
            Some(line) => line.report(&status),
            None => {
                let line = server.client.work_done("lackey", &status);
                progress.insert(task.to_string(), line);
            }
        }
        drop(progress);
        server.task_progressed(task, now);
    }

    /// The entry goes into the task's view: its journal holds the last 30.
    fn journal_entry(&self, task: &str, entry: &JournalEntry) {
        if let Some(server) = self.server() {
            server.task_journaled(task, entry);
        }
    }

    fn files_not_saved(&self, task: &TaskRecord) -> usize {
        self.server()
            .map_or(0, |server| server.count_unsaved(&task.id))
    }

    fn files_not_saved_named(&self, task: &TaskRecord) -> Vec<String> {
        self.server()
            .map_or_else(Vec::new, |server| server.unsaved_named(&task.id))
    }

    fn finished(&self, task: &TaskRecord, done_text: &str) {
        if let Some(server) = self.server() {
            server.task_finished(task, done_text);
            if task.state == TaskState::Waiting {
                server.task_parked_on_its_question(task);
            }
        }
    }
}

fn stopped_error() -> sorcerer_core::Error {
    sorcerer_core::Error::Config {
        file: PathBuf::from("lackey"),
        why: "the editor's server has stopped".into(),
    }
}

impl Server {
    /// A task's `write_file`, landed through the editor at the buffer's version:
    ///
    /// 1. the file's text now (the editor's, else the disk's); refused as moved on when it is
    ///    not what the task last looked at, or when the buffer has unsaved edits and the task
    ///    has neither written the file nor been sent its editor text yet (the agent's `Read`
    ///    shows the disk, so its text would undo the person's unsaved work);
    /// 2. one `workspace/applyEdit` (an edit at the version, or a created file), checked with
    ///    the host's `moved_on` first; waits for the editor's answer, then for it to report the
    ///    text;
    /// 3. the task's look, and the server's own look, move to the new text (so it is never
    ///    triaged as the person's), and the unit being written is drawn.
    pub(super) fn write_for_task(&self, task: &str, file: &Path, text: &str) -> Written {
        if !self.client.can_apply_edits() {
            return Written::Refused("the editor cannot apply edits from a server".into());
        }
        let path = self.editor_path(file);
        let now = self.client.text_of(&path);
        let before = now
            .as_ref()
            .map(|(_, text)| text.clone())
            .or_else(|| std::fs::read_to_string(&path).ok());
        if let Some(moved) = self.moved_since_task_looked(task, file, before.as_deref()) {
            return Written::MovedOn { now: moved };
        }
        if let Some((_, unsaved)) = &now
            && self.unsaved_and_unseen(task, file, &path, unsaved)
        {
            lock(&self.told_unsaved)
                .entry(task.to_string())
                .or_default()
                .insert(file.to_path_buf());
            self.task_looked_at(task, file, unsaved);
            return Written::MovedOn {
                now: unsaved.clone(),
            };
        }
        if before.is_none() && !self.client.can_create_files() {
            return Written::Refused("the editor cannot create files from a server".into());
        }
        let after = match &before {
            Some(base) => {
                in_base_line_endings(base, &self.with_questions_kept(task, file, base, text))
            }
            None => text.to_string(),
        };
        let snapshot = Snapshot {
            root: self.root.clone(),
            open: now
                .iter()
                .map(|(version, open_text)| {
                    let document = OpenDocument {
                        editor_path: path.clone(),
                        version: *version,
                        text: open_text.clone(),
                    };
                    (file.to_path_buf(), document)
                })
                .collect(),
        };
        let edits = line_edits(before.as_deref().unwrap_or(""), &after);
        let change = FileChange {
            path: file,
            new: before.is_none(),
            before: before.as_deref(),
            after: &after,
            edits: &edits,
        };
        if moved_on(&self.client, &snapshot, &[change]) {
            return Written::MovedOn {
                now: self.text_now(&path),
            };
        }
        let (edit, _) = workspace_edit(&[change], &snapshot, NewFiles::Created);
        let (sender, applied) = crossbeam_channel::bounded(1);
        self.client.apply_tool_edit(
            self.state_dir().as_deref(),
            &format!("lackey: {}", forward_slashes(file)),
            edit,
            move |answer| {
                let _ = sender.send(answer);
            },
        );
        match applied.recv_timeout(APPLIED_WITHIN) {
            Ok(answer) if answer.applied => {}
            Ok(answer) => {
                return Written::Refused(
                    answer
                        .failure_reason
                        .unwrap_or_else(|| "the editor did not apply it".into()),
                );
            }
            Err(_) => return Written::Refused("the editor did not answer the edit".into()),
        }
        self.wait_until_reported(&path, &after);
        self.task_looked_at(task, file, &after);
        self.task_wrote(task, file, &path, before.clone(), &after);
        self.looked_at_own_edit(&path, &after);
        let line = first_changed_line(before.as_deref().unwrap_or(""), &after).unwrap_or(1);
        self.work_writes_at(task, path, line, &after);
        Written::Landed { before }
    }

    /// The task's list of files gains the file, or its new text: the text before stays the one
    /// before its first write.
    fn task_wrote(
        &self,
        task: &str,
        file: &Path,
        path: &Path,
        before: Option<String>,
        after: &str,
    ) {
        let relative = forward_slashes(file);
        let mut writing = lock(&self.writing);
        let files = writing.entry(task.to_string()).or_default();
        match files.iter().position(|known| known.relative == relative) {
            Some(at) => files[at] = files[at].clone().written_again(after.to_string()),
            None => files.push(ShownFile::first_written(
                relative,
                path.to_path_buf(),
                before,
                after.to_string(),
            )),
        }
    }

    /// How many of a task's files hold its write unsaved: written by the task and neither saved
    /// nor closed since (a file the editor never reported counts as unsaved, as it is; one
    /// closed unsaved has lost the write and is not counted).
    ///
    /// Example: a task wrote 16 files into the editor's buffers and the person saved two: 14.
    pub(super) fn count_unsaved(&self, task: &str) -> usize {
        self.unsaved_named(task).len()
    }

    /// The task's files that hold its write unsaved, relative with `/`, in the order it first
    /// wrote them.
    pub(super) fn unsaved_named(&self, task: &str) -> Vec<String> {
        self.files_of_task(task)
            .into_iter()
            .filter(|file| file.saved == FileSaved::Unsaved)
            .map(|file| file.relative)
            .collect()
    }

    /// Whether the buffer's text is not the disk's while the task has neither written the file
    /// nor been sent the buffer's text: the agent can only have read the disk.
    ///
    /// Example: the person renamed `TooLate` to `TooLateToCancel`, unsaved; the agent's `Read`
    /// still shows `TooLate`, so its first `write_file` of that file is refused with the buffer.
    fn unsaved_and_unseen(&self, task: &str, file: &Path, path: &Path, editor_text: &str) -> bool {
        let disk = std::fs::read_to_string(path).unwrap_or_default();
        let seen = |known: &HashMap<String, HashSet<PathBuf>>| {
            known.get(task).is_some_and(|files| files.contains(file))
        };
        let relative = forward_slashes(file);
        let written = lock(&self.writing)
            .get(task)
            .is_some_and(|files| files.iter().any(|known| known.relative == relative));
        !same_text(&disk, editor_text) && !written && !seen(&lock(&self.told_unsaved))
    }

    /// Some editors (Neovim) answer an edit before they report it.
    fn wait_until_reported(&self, path: &Path, after: &str) {
        let deadline = Instant::now() + REPORTED_WITHIN;
        while Instant::now() < deadline {
            if self
                .client
                .text_of(path)
                .is_some_and(|(_, text)| same_text(&text, after))
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The file's text now when it is not what the task last looked at.
    fn moved_since_task_looked(
        &self,
        task: &str,
        file: &Path,
        now: Option<&str>,
    ) -> Option<String> {
        let looks = lock(&self.task_looks);
        let looked = looks.get(task)?.get(file)?;
        let now = now.unwrap_or_default();
        (!same_text(looked, now)).then(|| now.to_string())
    }

    /// Lackey wrote its own lines into a file a task has looked at: the task's look moves to
    /// the text with them, so they are neither the person's edits to it nor a reason to refuse
    /// its next write. A task with no looks (it has ended) is left so.
    pub(super) fn task_look_moves(&self, task: &str, file: &Path, text: &str) {
        if let Some(looks) = lock(&self.task_looks).get_mut(task) {
            looks.insert(file.to_path_buf(), text.to_string());
        }
    }

    /// A refusal handed the task the file's text now (the editor's, unsaved edits and all): it
    /// is the task's look, and the task counts as sent the buffer.
    pub(super) fn task_handed_text(&self, task: &str, file: &Path, text: &str) {
        lock(&self.told_unsaved)
            .entry(task.to_string())
            .or_default()
            .insert(file.to_path_buf());
        self.task_looked_at(task, file, text);
    }

    fn task_looked_at(&self, task: &str, file: &Path, text: &str) {
        lock(&self.task_looks)
            .entry(task.to_string())
            .or_default()
            .insert(file.to_path_buf(), text.to_string());
    }

    /// The person's edits in open files since the task last looked; the look moves to now. A
    /// file the task has no look at yet (opened since it started) starts its look now. The
    /// task's own conversation is no edit: its question and the answer typed under it are left
    /// out (`edit_without_conversation`).
    pub(super) fn edits_since_task_looked(&self, task: &str) -> Vec<FileEdit> {
        self.texts_changed_since_task_looked(task)
            .into_iter()
            .filter_map(|edit| self.edit_without_conversation(task, edit))
            .collect()
    }

    /// Each open file whose text is not what the task last saw, with both texts; the look
    /// moves to now.
    fn texts_changed_since_task_looked(&self, task: &str) -> Vec<FileEdit> {
        let mut open: Vec<(PathBuf, String)> = self.open_texts().into_iter().collect();
        open.sort();
        let mut looks = lock(&self.task_looks);
        let looked = looks.entry(task.to_string()).or_default();
        open.into_iter()
            .filter_map(
                |(file, now)| match looked.insert(file.clone(), now.clone()) {
                    Some(before) if !same_text(&before, &now) => Some(FileEdit {
                        path: forward_slashes(&file),
                        before,
                        after: now,
                    }),
                    _ => None,
                },
            )
            .collect()
    }

    /// Every open file of the project a model may be sent, and its text: a task's first look,
    /// and what its edits are found in. A fenced file, sorcerer's state (the journal) and git's
    /// are left out (see [`Server::may_send`]); when the fences cannot be opened, none is sent.
    pub(super) fn open_texts(&self) -> HashMap<PathBuf, String> {
        let Some(fences) = self
            .project()
            .and_then(|project| Fences::for_project(&project).ok())
        else {
            return HashMap::new();
        };
        self.client
            .open_paths()
            .into_iter()
            .filter(|path| self.may_send_under(path, &fences))
            .filter_map(|path| {
                let relative = path.strip_prefix(&self.root).ok()?.to_path_buf();
                let (_, text) = self.client.text_of(&path)?;
                Some((relative, text))
            })
            .collect()
    }
}
