//! Tasks from the editor: *do this* starts one (one at a time) on a thread of its own; its end
//! is a done message and a `✦` mark on the first changed line of each file it changed, with
//! *Show diff*, *Undo this task* and *Show journal*; saving every file it changed keeps it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lsp_types::MessageType;
use serde_json::json;
use sorcerer_core::adapters::jsonl_ledger::JsonlLedger;
use sorcerer_core::domain::project::Project;
use sorcerer_lsp::landing::{undo_edit, versioned_text_now};
use sorcerer_lsp::line_edits::first_changed_line;
use sorcerer_lsp::undo_plan::{FileDeletion, FileUndo, TakenBack, Undo, undo_of};
use sorcerer_lsp::uri_of;

use crate::adapters::jsonl_task_store::JsonlTaskStore;
use crate::adapters::markdown_journal::MarkdownJournal;
use crate::adapters::state_files::StateFiles;
use crate::adapters::task_runner::TaskRunner;
use crate::adapters::wiring::task_deps;
use crate::domain::config::{LackeyConfig, lackey_config};
use crate::domain::edits_text::FileEdit;
use crate::domain::log_text::{Estimate, OfferPrice, title_of};
use crate::domain::placement::PLACE_VERB;
use crate::domain::task::{FilesSettled, TaskRecord, TaskState};
use crate::domain::task_view::FileSaved;
use crate::ports::journal::Journal;
use crate::usecases::end_task::record_files_settled;
use crate::usecases::offer_task::offer_price;
use crate::usecases::run_task::{LiveTask, ResumeOrder, TaskDeps, TaskOrder};

use super::editor_port::LspEditor;
use super::server_state::{Server, lock};
use super::task_state::ViewedTask;
use super::working::TASK_WORKING;

/// A finished task, still marked.
#[derive(Debug, Clone)]
pub(super) struct ShownTask {
    pub record: TaskRecord,
    pub files: Vec<ShownFile>,
    /// What the task said about itself (its steps, journal and done message), kept so its view
    /// stays whole when another task has run since.
    pub viewed: ViewedTask,
}

impl ShownTask {
    /// Whether the person has just settled its last file (saved it or took it back), so the
    /// task is to be recorded so. A task that is over is recorded and leaves the shown tasks. A
    /// task waiting on its question stays shown once its files are settled on its record, and
    /// is not recorded again; one that wrote nothing has no files to settle.
    fn settles_now(&self) -> bool {
        let all = self.files.iter().all(|file| file.settled);
        let not_yet_recorded = self.record.files_settled.is_none() && !self.files.is_empty();
        all && (self.record.state.is_over() || not_yet_recorded)
    }
}

/// One file a task changed, while it runs and once it has finished.
#[derive(Debug, Clone)]
pub(super) struct ShownFile {
    pub relative: String,
    pub editor_path: PathBuf,
    pub new: bool,
    /// Its text before the task's first write; none for a file the task created.
    pub before: Option<String>,
    /// What the task last wrote.
    pub after: String,
    /// From 1.
    pub first_changed_line: u32,
    /// Saved, or undone: its mark is gone.
    pub settled: bool,
    /// Whether the task's text in it is saved: `Unsaved` at each write of the task, `Saved` at a
    /// save of the file or the task's undo, `ClosedUnsaved` when the file is closed unsaved.
    pub saved: FileSaved,
}

impl ShownFile {
    /// A file the task has just written for the first time.
    pub fn first_written(
        relative: String,
        editor_path: PathBuf,
        before: Option<String>,
        after: String,
    ) -> ShownFile {
        ShownFile {
            relative,
            editor_path,
            new: before.is_none(),
            first_changed_line: changed_line(before.as_deref(), &after),
            before,
            after,
            settled: false,
            saved: FileSaved::Unsaved,
        }
    }

    /// The same file written again: its text before stays the one before the first write, and
    /// a save before this write no longer counts.
    pub fn written_again(self, after: String) -> ShownFile {
        ShownFile {
            first_changed_line: changed_line(self.before.as_deref(), &after),
            after,
            saved: FileSaved::Unsaved,
            ..self
        }
    }

    /// Its mark gone: the person saved it or took it back.
    pub fn settled(self) -> ShownFile {
        ShownFile {
            settled: true,
            ..self
        }
    }

    /// The person saved it.
    pub fn saved(self) -> ShownFile {
        ShownFile {
            saved: FileSaved::Saved,
            ..self
        }
    }

    /// The person closed it: the task's write is lost if it was not saved.
    pub fn closed(self) -> ShownFile {
        let saved = match self.saved {
            FileSaved::Unsaved => FileSaved::ClosedUnsaved,
            standing => standing,
        };
        ShownFile { saved, ..self }
    }
}

/// The first line (from 1) where `after` differs from `before`; 1 when none does.
fn changed_line(before: Option<&str>, after: &str) -> u32 {
    first_changed_line(before.unwrap_or(""), after).unwrap_or(1)
}

/// Whether a task from the editor begins its own session or carries on a finished task's.
pub(super) enum TaskBegins {
    Fresh,
    /// The finished task's id.
    Continues(String),
}

const BUSY: &str = "lackey: a task is running; stop it first (lackey: Stop this task)";

impl Server {
    /// What an offer costs: `~$0.50 · sonnet`, or that the day's budget is spent.
    pub(super) fn offer_price(&self) -> OfferPrice {
        let unknown = |model: &str| OfferPrice {
            estimate: Estimate::Unknown,
            model: model.to_string(),
            task_cap: LackeyConfig::default().budget_per_task,
        };
        let Some(project) = self.project() else {
            return unknown("sonnet");
        };
        let config = lackey_config(&project).unwrap_or_default();
        let (Ok(state), Ok(ledger)) = (
            StateFiles::for_project(&project),
            JsonlLedger::for_project(&project),
        ) else {
            return unknown(&config.model);
        };
        offer_price(
            &JsonlTaskStore::at(state.tasks()),
            &ledger,
            self.cfg.clock.as_ref(),
            &config,
        )
    }

    /// *Do this* on a region: a task with the region's text as the instruction.
    pub(super) fn do_region(self: &Arc<Self>, id: &str) {
        if let Some(order) = self.order_of_region(id) {
            self.start_task(order, TaskBegins::Fresh);
        }
    }

    /// *Do this · continues "…"* on a region: a task with the region's text as the
    /// instruction, carrying on the finished task `earlier` on its session (R12).
    pub(super) fn continue_region(self: &Arc<Self>, id: &str, earlier: &str) {
        if let Some(order) = self.order_of_region(id) {
            self.start_task(order, TaskBegins::Continues(earlier.to_string()));
        }
    }

    /// The task a region asks for: its text as the instruction, at the line the person wrote
    /// it on (`Region::asked_line`), where that stands now.
    fn order_of_region(&self, id: &str) -> Option<TaskOrder> {
        let (_, record) = self.record(id)?;
        let path = self.root.join(&record.region.file);
        let text = self.text_now(&path);
        let line = record
            .region
            .asked_line(&text)
            .unwrap_or(record.region.lines.start + record.region.asked_at);
        let order = TaskOrder {
            instruction: record.region.text.trim().to_string(),
            file: record.region.file.clone(),
            text,
            line,
            unsaved: self.unsaved_edits(),
        };
        Some(order)
    }

    /// Starts a task on a thread, unless one runs; its line says `⟳ lackey: working…` from
    /// now to its end. Its first look is every open file now, in place before the agent starts (its first `write_file` is checked against it). The
    /// check and the start are under one hold of `runner`, so two *do this* at once start one
    /// task, and the runner kept is always the running task's (a stop reaches it).
    pub(super) fn start_task(self: &Arc<Self>, order: TaskOrder, begins: TaskBegins) {
        let Some(project) = self.trusted_project() else {
            return;
        };
        let mut current = lock(&self.runner);
        if current
            .as_ref()
            .is_some_and(|runner| !runner.all_live().is_empty())
        {
            return self.client.say(MessageType::WARNING, BUSY);
        }
        let runner = match self.runner_for(&project) {
            Ok(runner) => runner,
            Err(why) => {
                return self
                    .client
                    .say(MessageType::ERROR, &format!("lackey: {why:#}"));
            }
        };
        let first_look = self.open_texts();
        let asked_at = self.editor_path(Path::new(&order.file));
        let mut begun = None;
        let before_the_agent = |live: &Arc<LiveTask>| {
            lock(&self.task_looks).insert(live.id.clone(), first_look);
            *lock(&self.live_task) = Some(live.clone());
            self.work_begins(&live.id, &asked_at, order.line, TASK_WORKING, None);
            begun = Some(live.id.clone());
        };
        let started = match &begins {
            TaskBegins::Fresh => runner.start_with(&order, before_the_agent),
            TaskBegins::Continues(earlier) => {
                runner.continue_with(&order, earlier, before_the_agent)
            }
        };
        let started = match started {
            Ok(started) => started,
            Err(refused) => {
                // an agent that did not start shows no work, and has no view
                if let Some(id) = begun {
                    self.work_ends(&id);
                    *lock(&self.live_task) = None;
                }
                return self.client.say(MessageType::WARNING, &refused.text());
            }
        };
        *current = Some(runner.clone());
        drop(current);
        std::thread::spawn(move || {
            runner.follow(started);
        });
    }

    fn runner_for(self: &Arc<Self>, project: &Project) -> anyhow::Result<Arc<TaskRunner>> {
        let editor = Arc::new(LspEditor {
            server: Arc::downgrade(self),
        });
        let agent = (self.cfg.agent)(project)?;
        let deps = TaskDeps {
            decider: (self.cfg.decider)(project, PLACE_VERB),
            ..task_deps(
                project,
                self.cfg.cache.clone(),
                editor,
                agent,
                self.cfg.clock.clone(),
            )?
        };
        Ok(Arc::new(TaskRunner::open(deps)?))
    }

    /// The open files whose text in the editor is not their disk text.
    fn unsaved_edits(&self) -> Vec<FileEdit> {
        self.open_texts()
            .into_iter()
            .filter_map(|(file, now)| {
                let disk = std::fs::read_to_string(self.root.join(&file)).unwrap_or_default();
                (disk != now).then(|| FileEdit {
                    path: sorcerer_core::domain::paths::forward_slashes(&file),
                    before: disk,
                    after: now,
                })
            })
            .collect()
    }

    /// *Stop this task*.
    pub(super) fn stop_task(&self, id: &str) {
        let live = lock(&self.runner)
            .as_ref()
            .and_then(|runner| runner.live(id));
        if let Some(live) = live {
            live.cancel.cancel();
        }
    }

    /// lackey wrote lines of its own into a file of a live task's (`file` relative, with `/`):
    /// the task's own last write follows (`LiveTask::changed_by_lackey`).
    pub(super) fn lackey_wrote_for_task(&self, id: &str, file: &str, before: &str, after: &str) {
        let live = lock(&self.runner)
            .as_ref()
            .and_then(|runner| runner.live(id));
        if let Some(live) = live {
            live.changed_by_lackey(file, before, after);
        }
    }

    /// The running task's id, if one runs.
    pub(super) fn running_task(&self) -> Option<String> {
        let runner = lock(&self.runner).clone()?;
        runner.all_live().first().map(|live| live.id.clone())
    }

    /// The task ended: its line and then its progress line end (in that order, so a late
    /// report finds the line gone and starts no progress line), the marks go on every file it
    /// changed, then the done message.
    pub(super) fn task_finished(&self, task: &TaskRecord, done_text: &str) {
        self.work_ends(&task.id);
        if let Some(line) = lock(&self.progress).remove(&task.id) {
            line.end(None);
        }
        // a waiting task keeps its looks: its answer's resume tells the agent what changed since
        if task.state != TaskState::Waiting {
            lock(&self.task_looks).remove(&task.id);
        }
        let files = lock(&self.writing).remove(&task.id).unwrap_or_default();
        let paths: Vec<PathBuf> = files.iter().map(|file| file.editor_path.clone()).collect();
        lock(&self.shown).push(ShownTask {
            record: task.clone(),
            files,
            viewed: self.viewed_at_end(task, done_text),
        });
        *lock(&self.live_task) = None;
        if task.state != TaskState::Waiting {
            self.take_out_questions_of(task);
        }
        self.task_view_ends(task);
        for path in paths {
            self.publish(&path);
        }
        // the marks first: the done message is the person's cue to look at them
        let (kind, said) = match task.state {
            TaskState::Done => (MessageType::INFO, done_text.to_string()),
            TaskState::Waiting => (
                MessageType::INFO,
                format!("{done_text} · {} to answer", self.go_to_key()),
            ),
            _ => (MessageType::WARNING, done_text.to_string()),
        };
        self.client.say(kind, &said);
    }

    /// Resumes a waiting task with the person's answer, on a thread, as *do this* starts one:
    /// its line says `⟳ lackey: working…` again, its view starts from the files its earlier
    /// runs wrote, and the agent is told the person's edits since it stopped. Answers whether
    /// it resumed; a refusal (busy, the cap spent, the day spent) is said, and the task waits on.
    pub(super) fn resume_task(self: &Arc<Self>, id: &str, answer: &str) -> bool {
        let Some(project) = self.trusted_project() else {
            return false;
        };
        let mut current = lock(&self.runner);
        let runner = match self.runner_for(&project) {
            Ok(runner) => runner,
            Err(why) => {
                self.client
                    .say(MessageType::ERROR, &format!("lackey: {why:#}"));
                return false;
            }
        };
        let order = ResumeOrder {
            task: id.to_string(),
            answer: answer.to_string(),
            edits_since: self.edits_since_parked(id),
        };
        let earlier = self.shown_task(id);
        let mut begun = false;
        let started = runner.resume_with(&order, |live| {
            let record = live.record();
            if !lock(&self.task_looks).contains_key(id) {
                lock(&self.task_looks).insert(id.to_string(), self.open_texts());
            }
            *lock(&self.live_task) = Some(live.clone());
            let asked_at = self.editor_path(Path::new(&record.file));
            self.work_begins(id, &asked_at, record.line, TASK_WORKING, None);
            let files = earlier.as_ref().map(|shown| shown.files.clone());
            lock(&self.writing).insert(id.to_string(), files.unwrap_or_default());
            lock(&self.shown).retain(|shown| shown.record.id != id);
            begun = true;
        });
        let started = match started {
            Ok(started) => started,
            Err(refused) => {
                if begun {
                    self.work_ends(id);
                    *lock(&self.live_task) = None;
                    lock(&self.writing).remove(id);
                    lock(&self.shown).extend(earlier);
                }
                self.client.say(MessageType::WARNING, &refused.text());
                return false;
            }
        };
        *current = Some(runner.clone());
        drop(current);
        std::thread::spawn(move || {
            runner.follow(started);
        });
        true
    }

    /// The person's edits since a parked task last looked, when the server still holds its
    /// looks (it parked while this server ran); `None` after a restart.
    fn edits_since_parked(&self, id: &str) -> Option<Vec<FileEdit>> {
        if !lock(&self.task_looks).contains_key(id) {
            return None;
        }
        Some(self.edits_since_task_looked(id))
    }

    /// A parked task ended `done` without its answer (its question dismissed): its view says
    /// so, and the person is told.
    pub(super) fn task_settled_done(&self, record: &TaskRecord) {
        lock(&self.task_looks).remove(&record.id);
        let shown = {
            let mut shown = lock(&self.shown);
            let task = shown.iter_mut().find(|shown| shown.record.id == record.id);
            task.map(|task| {
                task.record = record.clone();
                task.clone()
            })
        };
        // a task no longer shown (a server started since it parked) has only its record
        let settled = shown.unwrap_or_else(|| ShownTask {
            record: record.clone(),
            files: Vec::new(),
            viewed: ViewedTask::of(record),
        });
        self.task_view_settled(&settled);
        self.client.say(
            MessageType::INFO,
            &format!(
                "lackey: question dismissed · {} is done",
                title_of(&record.instruction)
            ),
        );
    }

    /// The task's own text of a file, now that lackey changed it (its question taken out): its
    /// undo and its diff go from this text.
    pub(super) fn task_file_now(&self, id: &str, path: &Path, text: &str) {
        let follow = |files: &mut Vec<ShownFile>| {
            for file in files.iter_mut().filter(|file| file.editor_path == path) {
                file.after = text.to_string();
            }
        };
        if let Some(files) = lock(&self.writing).get_mut(id) {
            follow(files);
        }
        if let Some(task) = lock(&self.shown)
            .iter_mut()
            .find(|shown| shown.record.id == id)
        {
            follow(&mut task.files);
        }
    }

    /// The task's text of a file before its first write, without lackey's own lines in it
    /// (a question placed before that write): `without` gives the text with them out, or
    /// `None` when they are not there. Its undo and its diff then start from the person's text.
    pub(super) fn task_file_before_without(
        &self,
        id: &str,
        path: &Path,
        without: &dyn Fn(&str) -> Option<String>,
    ) {
        let follow = |files: &mut Vec<ShownFile>| {
            for file in files.iter_mut().filter(|file| file.editor_path == path) {
                if let Some(cleared) = file.before.as_deref().and_then(without) {
                    file.before = Some(cleared);
                }
            }
        };
        if let Some(files) = lock(&self.writing).get_mut(id) {
            follow(files);
        }
        if let Some(task) = lock(&self.shown)
            .iter_mut()
            .find(|shown| shown.record.id == id)
        {
            follow(&mut task.files);
        }
    }

    fn journal(&self) -> Option<MarkdownJournal> {
        let project = self.project()?;
        Some(MarkdownJournal::at(
            StateFiles::for_project(&project).ok()?.task_dirs(),
        ))
    }

    pub(super) fn shown_task(&self, id: &str) -> Option<ShownTask> {
        lock(&self.shown)
            .iter()
            .find(|shown| shown.record.id == id)
            .cloned()
    }

    /// *Show diff*: the file's text before the task against now, in the editor's diff view
    /// (`sorcerer/showDiff`), else the before-text opened as a file.
    pub(super) fn show_diff(&self, id: &str, path: &Path) {
        let Some(shown) = self.shown_task(id) else {
            return;
        };
        let Some(file) = shown.files.iter().find(|file| file.editor_path == path) else {
            return;
        };
        let before = file.before.clone().unwrap_or_default();
        let title = format!("lackey: {} · before", title_of(&shown.record.instruction));
        let params = json!({ "uri": uri_of(path), "before": before, "title": title });
        if self.client.notify_sorcerer("sorcerer/showDiff", params) {
            return;
        }
        if let Some(journal) = self.journal() {
            let before_file = journal
                .path(id)
                .with_file_name("before")
                .join(&file.relative);
            if before_file.exists() {
                return self.client.show_document(&before_file, None);
            }
        }
        self.client.say(
            MessageType::INFO,
            "lackey: the file is new; there is no text before",
        );
    }

    /// *Show journal*.
    pub(super) fn show_journal(&self, id: &str) {
        if let Some(journal) = self.journal() {
            self.client.show_document(&journal.path(id), None);
        }
    }

    /// *Undo this task*: every file back to its text before, in one edit; a file the person
    /// edited since is left alone and named.
    pub(super) fn undo_task(self: &Arc<Self>, id: &str) {
        let Some(shown) = self.shown_task(id) else {
            return;
        };
        let deletion = if self.client.can_delete_files() {
            FileDeletion::Allowed
        } else {
            FileDeletion::NotAllowed
        };
        let mut undos: Vec<Undo> = Vec::new();
        let mut kept: Vec<String> = Vec::new();
        for file in shown.files.iter().filter(|file| !file.settled) {
            let taken = TakenBack {
                editor_path: &file.editor_path,
                new: file.new,
                before: file.before.as_deref(),
                after: &file.after,
            };
            match undo_of(
                &taken,
                versioned_text_now(&self.client, &file.editor_path),
                deletion,
            ) {
                FileUndo::Undo(undo) => undos.push(undo),
                FileUndo::Nothing => {}
                FileUndo::Edited => kept.push(file.relative.clone()),
            }
        }
        if undos.is_empty() {
            return self
                .client
                .say(MessageType::WARNING, &undo_refused_text(&kept));
        }
        let edit = undo_edit(undos.iter().map(Undo::undoing).collect());
        let server = Arc::clone(self);
        let id = id.to_string();
        self.client.apply_tool_edit(
            self.state_dir().as_deref(),
            &format!("lackey: undo {}", title_of(&shown.record.instruction)),
            edit,
            move |answer| {
                if answer.applied {
                    server.task_undone(&id, &kept);
                } else {
                    server.client.say(
                        MessageType::WARNING,
                        "lackey: the editor did not apply the undo",
                    );
                }
            },
        );
    }

    fn task_undone(&self, id: &str, kept: &[String]) {
        let Some(shown) = self.shown_task(id) else {
            return;
        };
        let files: Vec<ShownFile> = shown.files.iter().cloned().map(ShownFile::saved).collect();
        let record = self.files_settled(&shown.record, &files, FilesSettled::Undone);
        self.forget_said(id);
        self.task_view_settled(&ShownTask {
            record,
            files,
            ..shown.clone()
        });
        for file in &shown.files {
            self.looked_at_own_edit(&file.editor_path, file.before.as_deref().unwrap_or(""));
            self.publish(&file.editor_path);
        }
        let mut said = format!("lackey: undid {}", title_of(&shown.record.instruction));
        if !kept.is_empty() {
            said.push_str(&format!("; left {} as you edited them", kept.join(", ")));
        }
        self.client.say(MessageType::INFO, &said);
    }

    fn forget_said(&self, id: &str) {
        let paths: Vec<PathBuf> = {
            let mut said = lock(&self.said);
            said.values_mut()
                .for_each(|marks| marks.retain(|mark| mark.task != id));
            said.keys().cloned().collect()
        };
        for path in paths {
            self.publish(&path);
        }
    }

    /// A save of a file a task changed: the file is saved in its view, whether the task runs or
    /// has finished, and the view is sent again. A finished task is kept there; once every file
    /// is saved its marks go and the task is recorded `kept`, or, while it waits on its
    /// question, still waiting with its files kept (`files_settled`).
    pub(super) fn keep_on_save(self: &Arc<Self>, path: &Path) {
        if let Some(running) = self.running_task_saved(path) {
            self.task_changed(&running);
        }
        let kept: Vec<ShownTask>;
        let mut saved: Vec<String> = Vec::new();
        {
            let mut shown = lock(&self.shown);
            for task in shown.iter_mut() {
                for file in task
                    .files
                    .iter_mut()
                    .filter(|file| file.editor_path == path)
                {
                    *file = file.clone().saved();
                    file.settled = true;
                    saved.push(task.record.id.clone());
                }
            }
            kept = shown
                .iter()
                .filter(|task| task.settles_now())
                .cloned()
                .collect();
        }
        for task in &kept {
            let record = self.files_settled(&task.record, &task.files, FilesSettled::Kept);
            self.forget_said(&task.record.id);
            self.task_view_settled(&ShownTask {
                record,
                ..task.clone()
            });
        }
        let still_shown = saved
            .iter()
            .filter(|id| !kept.iter().any(|task| &&task.record.id == id));
        for id in still_shown {
            self.task_changed(id);
        }
        self.publish(path);
    }

    /// Records that the person saved, or took back, every file of a shown task, and gives the
    /// task's record back (`record_files_settled`).
    ///
    /// A task that is over is kept or undone and leaves the shown tasks. One that waits on its
    /// question stays shown with `files` and no mark left, so its view still says it waits for
    /// an answer, and its answer still finds it.
    fn files_settled(
        &self,
        record: &TaskRecord,
        files: &[ShownFile],
        settled: FilesSettled,
    ) -> TaskRecord {
        let record = match self
            .project()
            .and_then(|project| StateFiles::for_project(&project).ok())
        {
            Some(state) => record_files_settled(
                record,
                settled,
                &JsonlTaskStore::at(state.tasks()),
                self.cfg.clock.as_ref(),
            ),
            None => record
                .clone()
                .with_files_settled(settled, self.cfg.clock.now()),
        };
        let mut shown = lock(&self.shown);
        if record.state.is_over() {
            shown.retain(|known| known.record.id != record.id);
        } else if let Some(known) = shown.iter_mut().find(|known| known.record.id == record.id) {
            known.record = record.clone();
            known.files = files.iter().cloned().map(ShownFile::settled).collect();
        }
        record
    }

    /// The running task's file at `path` saved, if it wrote one there; answers the task.
    fn running_task_saved(&self, path: &Path) -> Option<String> {
        let mut writing = lock(&self.writing);
        writing.iter_mut().find_map(|(task, files)| {
            let file = files.iter_mut().find(|file| file.editor_path == path)?;
            *file = file.clone().saved();
            Some(task.clone())
        })
    }

    /// A file closed in the editor: a task's write in it that was not saved is lost
    /// (`FileSaved::ClosedUnsaved`), in the running task's list and in the finished tasks';
    /// each task that lost one has its view sent again.
    ///
    /// Example: a task wrote `a.txt` and the person closed it with `:bd!`: the task's view
    /// shows `a.txt` as `closedUnsaved`, and the done message no longer counts it as not
    /// saved.
    pub(super) fn file_closed(self: &Arc<Self>, path: &Path) {
        let running: Vec<String> = lock(&self.writing)
            .iter_mut()
            .filter_map(|(task, files)| lost_on_close(files, path).then(|| task.clone()))
            .collect();
        let finished: Vec<String> = lock(&self.shown)
            .iter_mut()
            .filter_map(|task| lost_on_close(&mut task.files, path).then(|| task.record.id.clone()))
            .collect();
        for task in running.iter().chain(&finished) {
            self.task_changed(task);
        }
    }

    /// The files of task `id`, running or finished and still listed, as its view shows them.
    pub(super) fn files_of_task(&self, id: &str) -> Vec<ShownFile> {
        if let Some(files) = lock(&self.writing).get(id) {
            return files.clone();
        }
        self.shown_task(id)
            .map(|shown| shown.files)
            .unwrap_or_default()
    }

    /// The finished tasks marked on a line (from 1) of a file.
    pub(super) fn tasks_marked_at(&self, path: &Path, line: u32) -> Vec<String> {
        lock(&self.shown)
            .iter()
            .filter(|shown| {
                shown.files.iter().any(|file| {
                    !file.settled && file.editor_path == path && file.first_changed_line == line
                })
            })
            .map(|shown| shown.record.id.clone())
            .collect()
    }
}

/// Marks the file at `path` closed in `files`; answers whether a task's unsaved write was lost.
fn lost_on_close(files: &mut [ShownFile], path: &Path) -> bool {
    files
        .iter_mut()
        .filter(|file| file.editor_path == path && file.saved == FileSaved::Unsaved)
        .fold(false, |_, file| {
            *file = file.clone().closed();
            true
        })
}

fn undo_refused_text(kept: &[String]) -> String {
    if kept.is_empty() {
        "lackey: nothing to undo; every file is as it was".to_string()
    } else {
        format!("lackey: not undone: you edited {} since", kept.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_written_after_its_save_is_unsaved_again() {
        let written = ShownFile::first_written(
            "a.txt".into(),
            PathBuf::from("/p/a.txt"),
            Some("x = 1\n".into()),
            "x = 2\n".into(),
        );
        assert_eq!(written.saved, FileSaved::Unsaved);
        let saved = written.saved();
        assert_eq!(saved.saved, FileSaved::Saved);
        let again = saved.written_again("x = 3\n".into());
        assert_eq!(again.saved, FileSaved::Unsaved);
        assert_eq!(
            again.before.as_deref(),
            Some("x = 1\n"),
            "the text before stays"
        );
    }

    #[test]
    fn a_file_closed_unsaved_has_lost_the_tasks_write_until_the_task_writes_it_again() {
        let written = ShownFile::first_written(
            "a.txt".into(),
            PathBuf::from("/p/a.txt"),
            Some("x = 1\n".into()),
            "x = 2\n".into(),
        );
        let closed = written.closed();
        assert_eq!(closed.saved, FileSaved::ClosedUnsaved);
        assert_eq!(
            closed.clone().saved().closed().saved,
            FileSaved::Saved,
            "closing a saved file loses nothing"
        );
        assert_eq!(
            closed.written_again("x = 3\n".into()).saved,
            FileSaved::Unsaved
        );
    }
}
