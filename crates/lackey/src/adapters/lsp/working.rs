//! What lackey is working on, drawn where the person looks: each question being answered,
//! each claim being checked and the running task say so at the end of their line
//! (`⟳ lackey: researching…`) from the start of the work to its end, through
//! `sorcerer/working`; an answer or a check also has a line in the editor's status
//! (`$/progress`). Several things can be worked on at once, so every place is sent each time.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sorcerer_lsp::line_edits::line_after_edit;
use sorcerer_lsp::{WorkDone, WorkingPlace};

use crate::domain::region_record::RegionRecord;
use crate::domain::triage::Kind;
use crate::ports::reply_watch::ReplyWatch;

use super::server_state::{Server, lock, send_newest};

/// What a task's line says before its agent has said what it does.
pub(super) const TASK_WORKING: &str = "\u{27f3} lackey: working\u{2026}";
const RESEARCHING: &str = "\u{27f3} lackey: researching\u{2026}";
/// What the editor draws after the unit being written.
const WRITING: &str = "\u{27f3} lackey: writing\u{2026}";
const CHECKING: &str = "\u{27f3} lackey: checking\u{2026}";

/// One thing being worked on: where it is drawn, and its status line if it has one of its own.
pub(super) struct WorkingOn {
    place: WorkingPlace,
    status: Option<WorkDone>,
    /// The file's text that the place's line counts in: each change the editor reports is
    /// compared with it to move the line.
    text: String,
}

impl Server {
    /// Starts showing the work `key` (a task's id, a region's id) at a line (from 1) of a file.
    /// With a status text, the editor's status line says it too. Answers `false`, showing
    /// nothing new, when `key` is already being worked on.
    pub(super) fn work_begins(
        &self,
        key: &str,
        path: &Path,
        line: u32,
        text: &str,
        status: Option<&str>,
    ) -> bool {
        {
            let mut working = lock(&self.working);
            if working.contains_key(key) {
                return false;
            }
            let status = status.map(|status| self.client.work_done("lackey", status));
            working.insert(
                key.to_string(),
                WorkingOn {
                    place: place(path, line, text),
                    status,
                    text: self.text_now(path),
                },
            );
        }
        self.send_working();
        true
    }

    /// The work `key` says something new: what its agent does now, at the place where it
    /// began. Answers `false`, showing nothing, when `key` is not being worked on.
    pub(super) fn work_says(&self, key: &str, text: &str) -> bool {
        {
            let mut working = lock(&self.working);
            let Some(on) = working.get_mut(key) else {
                return false;
            };
            on.place.text = text.to_string();
        }
        self.send_working();
        true
    }

    /// The task `key` wrote at a line (from 1) of a file, whose text is now `text`:
    /// `⟳ lackey: writing…` is drawn there, as a second place beside the task's own, which stays
    /// where it was asked. Nothing when `key` is not being worked on.
    pub(super) fn work_writes_at(&self, key: &str, path: PathBuf, line: u32, text: &str) {
        {
            let mut working = lock(&self.working);
            if !working.contains_key(key) {
                return;
            }
            let at = WorkingOn {
                place: place(&path, line, WRITING),
                status: None,
                text: text.to_string(),
            };
            working.insert(writing_key(key), at);
        }
        self.send_working();
    }

    /// The editor reported a file's new text: every place in it moves with the lines added or
    /// removed above it (the person's typing and a task's own writes alike), so a task's mark
    /// stays on its instruction.
    ///
    /// Example: two lines typed at the top of the file move a mark on line 5 to line 7.
    pub(super) fn work_follows_edit(&self, path: &Path, text: &str) {
        let moved: Vec<bool> = lock(&self.working)
            .values_mut()
            .filter(|on| on.place.path == path)
            .map(|on| on.follow(text))
            .collect();
        if moved.contains(&true) {
            self.send_working();
        }
    }

    /// The work `key` ended: its line (and the second one a task draws where it writes) and its
    /// status line are cleared.
    pub(super) fn work_ends(&self, key: &str) {
        let ended = {
            let mut working = lock(&self.working);
            working.remove(&writing_key(key));
            working.remove(key)
        };
        let Some(ended) = ended else {
            return;
        };
        if let Some(status) = ended.status {
            status.end(None);
        }
        self.send_working();
    }

    /// The line (from 1) the work `key` is drawn on now, if it is being worked on.
    pub(super) fn work_line(&self, key: &str) -> Option<u32> {
        lock(&self.working).get(key).map(|on| on.place.line)
    }

    /// Every place being worked on, sent at once, while no other thread can change them: of
    /// two threads that change places and send, the one sending last sends the newest list.
    fn send_working(&self) {
        send_newest(&self.working, places_in_key_order, |places| {
            self.client.show_working_each(&places);
        });
    }
}

/// The places, sorted by their keys, so a task's own place comes before where it writes.
fn places_in_key_order(working: &HashMap<String, WorkingOn>) -> Vec<WorkingPlace> {
    let mut places: Vec<(&String, &WorkingOn)> = working.iter().collect();
    places.sort_by(|a, b| a.0.cmp(b.0));
    places.into_iter().map(|(_, on)| on.place.clone()).collect()
}

impl WorkingOn {
    /// The place's line in the file's new text; whether it moved.
    fn follow(&mut self, text: &str) -> bool {
        let line = line_after_edit(&self.text, text, self.place.line);
        self.text = text.to_string();
        std::mem::replace(&mut self.place.line, line) != line
    }
}

/// The key of the second place a task draws, where it writes: `<task>:at`, which sorts after
/// the task's own.
fn writing_key(task: &str) -> String {
    format!("{task}:at")
}

fn place(path: &Path, line: u32, text: &str) -> WorkingPlace {
    WorkingPlace {
        path: path.to_path_buf(),
        line,
        text: text.to_string(),
    }
}

/// The server as the answer use case's watch: a question says `researching…` on the line the
/// person wrote it on (`Region::asked_line`), a claim `checking…`, and the status line names
/// it.
pub(super) struct LineWatch {
    pub server: Arc<Server>,
    pub path: PathBuf,
    pub text: String,
}

impl ReplyWatch for LineWatch {
    fn begins(&self, record: &RegionRecord) -> bool {
        let line = record
            .region
            .asked_line(&self.text)
            .unwrap_or(record.region.lines.start + record.region.asked_at);
        let (inline, doing) = match record.acting_kind() {
            Some(Kind::Claim) => (CHECKING, "checking"),
            _ => (RESEARCHING, "researching"),
        };
        let status = format!("{doing}: {}", short(&record.region.text));
        let began =
            self.server
                .work_begins(&record.region.id, &self.path, line, inline, Some(&status));
        if began {
            self.server.publish(&self.path);
        }
        began
    }

    fn ends(&self, record: &RegionRecord) {
        self.server.work_ends(&record.region.id);
    }
}

/// The region's text on one line, cut at 40 characters: `why is the tax not in here?`.
fn short(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(40) {
        Some((at, _)) => format!("{}\u{2026}", &line[..at]),
        None => line,
    }
}
