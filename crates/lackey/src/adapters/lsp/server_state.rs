//! What the server's threads share: the editor, the project root, the last looks, the marks,
//! the pending questions, the tasks.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sorcerer_core::domain::fences::{Fences, is_in_notes};
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::domain::project::Project;
use sorcerer_core::domain::trust::needs_trust;
use sorcerer_lsp::{Client, Jobs, WorkDone};

use crate::adapters::task_runner::TaskRunner;
use crate::domain::mediums::MarkSeverity;
use crate::usecases::run_task::LiveTask;

use super::asks::{PendingAsk, PendingChoice};
use super::placed::TaskReplies;
use super::server_config::ServerConfig;
use super::task_state::{TaskSends, ViewedTask};
use super::tasks::{ShownFile, ShownTask};
use super::working::WorkingOn;

/// The server, shared by the main loop, the idle jobs, the task's thread and its helpers'.
pub(super) struct Server {
    pub cfg: ServerConfig,
    pub client: Client,
    pub root: PathBuf,
    pub jobs: Jobs,
    /// Each open file's text at the last look, by the editor's path: the person's edits are
    /// what changed since. The server's own edits move it too, so they are never triaged.
    pub looks: Mutex<HashMap<PathBuf, String>>,
    /// `.git/HEAD` at the last look: a checkout or a pull moves it, and then every look starts
    /// over, saying nothing.
    pub head: Mutex<Option<String>>,
    /// The task that runs, with its runner (one at a time).
    pub runner: Mutex<Option<Arc<TaskRunner>>>,
    /// Each running task's look at each file (relative): what it last saw or wrote.
    pub task_looks: Mutex<HashMap<String, HashMap<PathBuf, String>>>,
    /// The files each running task has written, in the order it first wrote them: its text
    /// before and after, for its undo, its diff and its view.
    pub writing: Mutex<HashMap<String, Vec<ShownFile>>>,
    /// The files (relative) each running task was sent the editor's unsaved text of, so its
    /// next `write_file` there may land.
    pub told_unsaved: Mutex<HashMap<String, HashSet<PathBuf>>>,
    /// Each running task's progress line.
    pub progress: Mutex<HashMap<String, WorkDone>>,
    /// What is being worked on now (a task, a question, a claim), by its key, drawn on its line.
    pub working: Mutex<HashMap<String, WorkingOn>>,
    /// The finished tasks still marked.
    pub shown: Mutex<Vec<ShownTask>>,
    /// The marks a task's agent put, by the editor's path.
    pub said: Mutex<HashMap<PathBuf, Vec<SaidMark>>>,
    /// The permission questions waiting on a line (an editor with no picker).
    pub asks: Mutex<Vec<PendingChoice>>,
    /// The agent's questions up in the editor: waited on, parked, or answered and kept until
    /// their task ends.
    pub questions: Mutex<Vec<PendingAsk>>,
    /// How many questions have been put on a line: each one's id is `<task>-<count>`, never
    /// reused, even when two subagents ask at once and an earlier question is gone.
    pub asks_put: AtomicU64,
    /// The running task, as its view reads it (its record, its start).
    pub live_task: Mutex<Option<Arc<LiveTask>>>,
    /// What the latest task said about itself, for its view (`sorcerer/task`).
    pub viewed: Mutex<Option<ViewedTask>>,
    /// When the view was last sent, so it is sent at most four times a second.
    pub task_sends: Mutex<TaskSends>,
    /// A task's replies, each with where it is: placed by Jev, moved by the person, or waiting
    /// on its instruction's line.
    pub task_replies: Mutex<TaskReplies>,
    /// Held while one answer is placed, moved or dismissed, so each of those reads the record
    /// as the one before left it and an answer is placed at most once.
    pub placing: Mutex<()>,
}

/// A mark the agent put with `mark`.
#[derive(Debug, Clone)]
pub(super) struct SaidMark {
    pub task: String,
    pub line: u32,
    pub text: String,
    pub severity: MarkSeverity,
}

impl Server {
    pub fn new(cfg: ServerConfig, client: Client, root: PathBuf) -> Server {
        Server {
            cfg,
            client,
            root,
            jobs: Jobs::new(),
            looks: Mutex::default(),
            head: Mutex::default(),
            runner: Mutex::default(),
            task_looks: Mutex::default(),
            writing: Mutex::default(),
            told_unsaved: Mutex::default(),
            progress: Mutex::default(),
            working: Mutex::default(),
            shown: Mutex::default(),
            said: Mutex::default(),
            asks: Mutex::default(),
            questions: Mutex::default(),
            asks_put: AtomicU64::new(0),
            live_task: Mutex::default(),
            viewed: Mutex::default(),
            task_sends: Mutex::default(),
            task_replies: Mutex::default(),
            placing: Mutex::default(),
        }
    }

    /// The project, opened afresh; `None` (and logged) when it does not open.
    /// The project's state directory, where an edit sent to the editor is noted as a tool's;
    /// `None` when the project does not open.
    pub(super) fn state_dir(&self) -> Option<PathBuf> {
        self.project()?.state_dir().ok()
    }

    pub fn project(&self) -> Option<Project> {
        match (self.cfg.open)(&self.root) {
            Ok(project) => Some(project),
            Err(e) => {
                self.client
                    .log(&format!("lackey: the project does not open: {e:#}"));
                None
            }
        }
    }

    /// The project when it is trusted; an untrusted one is said once and gives none.
    pub fn trusted_project(&self) -> Option<Project> {
        let project = self.project()?;
        let trusted = needs_trust(&project).is_empty()
            || self
                .cfg
                .trust
                .as_ref()
                .is_some_and(|list| list.is_trusted(&project.root));
        if !trusted {
            self.client
                .say_once("untrusted", lsp_types::MessageType::WARNING, NOT_TRUSTED);
            return None;
        }
        Some(project)
    }

    /// The editor's path as the project names it: relative to the root, with `/`; `None` for a
    /// file outside the project, under `.git/`, or under `.sorcerer/` but not in its notes
    /// (`.sorcerer/notes/`, worked on like any file). The fences judge the resolved path after.
    pub fn relative(&self, path: &Path) -> Option<String> {
        let relative = path.strip_prefix(&self.root).ok()?;
        let text = forward_slashes(relative);
        let sorcerers_own = text.starts_with(".sorcerer/") && !is_in_notes(relative);
        (!sorcerers_own && !text.starts_with(".git/")).then_some(text)
    }

    /// Whether a file's text may be read for a model (the agent, Jev, the researcher): inside
    /// the project, not sorcerer's or git's own, and not fenced. The fences are opened afresh,
    /// so a `not_evidence` entry added since holds at once; when the project does not open,
    /// nothing may be.
    ///
    /// Example: `.env`, `docs/plans/launch.md` under `not_evidence = ["docs/plans"]` and a
    /// task's journal open in a buffer are never fed to the agent, typed into or not.
    pub fn may_send(&self, path: &Path) -> bool {
        self.project()
            .and_then(|project| Fences::for_project(&project).ok())
            .is_some_and(|fences| self.may_send_under(path, &fences))
    }

    /// [`Server::may_send`] under fences already opened.
    pub fn may_send_under(&self, path: &Path, fences: &Fences) -> bool {
        self.relative(path).is_some() && fences.allows(path)
    }

    /// The editor's path of a file relative to the root.
    pub fn editor_path(&self, relative: &Path) -> PathBuf {
        self.root.join(relative)
    }

    /// A file's text as the editor has it, else as the disk has it, else empty.
    pub fn text_now(&self, path: &Path) -> String {
        self.text_held(path).unwrap_or_default()
    }

    /// A file's text as the editor has it, else as the disk has it; `None` when neither has
    /// the file.
    pub fn text_held(&self, path: &Path) -> Option<String> {
        self.client
            .text_of(path)
            .map(|(_, text)| text)
            .or_else(|| std::fs::read_to_string(path).ok())
    }
}

/// What an untrusted project is told, once.
pub(super) const NOT_TRUSTED: &str =
    "lackey: this project is not trusted; run \"lackey trust\" in it";

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Reads what a mutex holds and sends it, keeping the lock until the send is done, so no other
/// thread can change it and send in between: the last thing sent is always the newest.
///
/// Example: the main thread reads the marks to send after the person typed, and the task's
/// thread adds a `writing…` mark. Had the lock been let go between the read and the send, the
/// task's thread could send both marks first and the main thread then send its older list,
/// leaving the editor without the `writing…` mark.
///
/// The send must not wait on this lock or on anything that waits on it. Lackey's sends hand a
/// message to the connection's writer thread and wait until it takes it (the channel holds no
/// message, so a send waits while the one before is written to the editor); the writer thread
/// takes no lock of the server's, so the wait always ends while the editor reads.
pub(super) fn send_newest<T, S>(
    mutex: &Mutex<T>,
    read: impl FnOnce(&T) -> S,
    send: impl FnOnce(S),
) {
    let held = lock(mutex);
    send(read(&held));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// 2026-12-04: the main thread read the marks, the task's thread added one and sent, then
    /// the main thread sent what it had read, and the editor lost the new mark.
    #[test]
    fn a_send_held_up_after_its_read_is_never_overtaken_by_a_newer_one() {
        let (marks, sent) = (&Mutex::new(1), &Mutex::new(Vec::new()));
        let (in_send, older_is_sending) = mpsc::channel();
        let (open_gate, gate) = mpsc::channel();
        std::thread::scope(|scope| {
            let older = scope.spawn(move || {
                send_newest(
                    marks,
                    |marks| *marks,
                    |marks| {
                        in_send.send(()).unwrap();
                        gate.recv().unwrap();
                        lock(sent).push(marks);
                    },
                );
            });
            older_is_sending.recv().unwrap();
            let changed_while_older_sends = marks.try_lock().map(|mut marks| *marks = 2).is_ok();
            if changed_while_older_sends {
                send_newest(marks, |marks| *marks, |marks| lock(sent).push(marks));
            }
            open_gate.send(()).unwrap();
            older.join().unwrap();
            if !changed_while_older_sends {
                *lock(marks) = 2;
                send_newest(marks, |marks| *marks, |marks| lock(sent).push(marks));
            }
        });
        let sent = lock(sent).clone();
        assert_eq!(sent.last(), Some(&2), "sent: {sent:?}");
    }
}
