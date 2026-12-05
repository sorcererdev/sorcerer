//! Placed replies in the editor: an answer placed once its question is saved (written under the
//! question with its origin line, or a dated note opened beside the code, R4), the overrule
//! actions (*Put inline*, *Move to a note*), and an inline answer taken out again; a task's
//! reply (a `note`, its final text) placed under its instruction or in the task's note, or
//! waiting on the instruction's line when Jev cannot be asked (R6), and kept with where it is
//! so it can be moved or dismissed like an answer.
//!
//! An edit is sent at the version of the buffer it was made from and its answer waited for: when
//! the person typed in between, the editor refuses it and the reply waits on its mark instead of
//! being recorded somewhere it is not.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lsp_types::MessageType;
use sorcerer_core::Cancel;
use sorcerer_core::adapters::jsonl_ledger::JsonlLedger;
use sorcerer_core::domain::fences::NOTES_DIR;
use sorcerer_core::domain::language::CommentMarks;
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::domain::project::Project;
use sorcerer_core::domain::unit::Span;
use sorcerer_lsp::landing::{FileChange, NewFiles, OpenDocument, Snapshot, workspace_edit};
use sorcerer_lsp::line_edits::line_edits;

use crate::adapters::notes_dir::{NotesDir, task_note_entry};
use crate::domain::config::lackey_config;
use crate::domain::jev_window::JevWindow;
use crate::domain::log_text::asked_text;
use crate::domain::placement::{
    AskedIn, InlineFit, PLACE_VERB, Placed, Placement, QUESTION_START, ReplyKind, ReplyPlace,
    ReplyToPlace, comment_fit,
};
use crate::domain::region::{RegionPlace, region_id};
use crate::domain::region_record::{PlacementLabel, RegionRecord, Reply, ReplyVerdict};
use crate::domain::task::TaskRecord;
use crate::domain::triage_context::{around_text, section_of};
use crate::ports::editor::TaskReply;
use crate::ports::region_store::RegionStore;
use crate::ports::reply_places::ReplyPlaces;
use crate::ports::syntax::Syntax;
use crate::usecases::answer_regions::ANSWER_MODEL;
use crate::usecases::label_region::{label_placement, label_reply_placement};
use crate::usecases::place_reply::{Origin, PlaceDeps, place_reply, write_as};

use super::editor_port::APPLIED_WITHIN;
use super::server_state::{Server, lock};

/// What is said when a reply cannot be moved or dismissed now.
pub(super) const NOT_MOVED: &str =
    "lackey: the file changed while I was taking my text out of it; try again";

/// Whether the editor applied an edit lackey sent it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Landed {
    Applied,
    /// The buffer was not at the version the edit was made from (the person typed), or the
    /// editor did not answer.
    Refused,
}

/// What became of a reply's inline text that was to be taken out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TakenOut {
    /// It is out, or the person changed it since and it is theirs now.
    Done,
    /// It is still there as written: the file is not open, or the editor refused the edit.
    NotNow,
}

impl Server {
    /// The answers replied on save, each placed where Jev says and kept with where it went;
    /// verdicts on claims stay on their marks.
    pub(super) fn place_answers(self: &Arc<Self>, project: &Project, replied: &[RegionRecord]) {
        let Some(regions) = self.region_store(project) else {
            return;
        };
        for record in replied.iter().filter(|record| is_an_answer(record)) {
            self.place_once(project, regions.as_ref(), &record.region.id);
        }
    }

    /// One answer placed, unless it no longer waits to be: the record is read again under
    /// `Server::placing`, which *Put inline*, *Move to a note* and *Dismiss* hold too, so an
    /// answer the person placed or dismissed in the moment since it was stored is left alone,
    /// and a click made while Jev is asked waits and then finds it placed.
    fn place_once(self: &Arc<Self>, project: &Project, regions: &dyn RegionStore, id: &str) {
        let _one_at_a_time = lock(&self.placing);
        let Some(record) = regions.get(id).filter(waits_to_be_placed) else {
            return;
        };
        let placed = self.place_answer(project, &record);
        let _ = regions.put(&[with_placed(&record, placed)]);
    }

    /// One answer placed: Jev asked what it is and where it was asked, then written there. An
    /// answer whose question is no longer in the file as it was asked (the person changed it
    /// during the research) is never written inline: Jev's answer sends it to a note.
    fn place_answer(self: &Arc<Self>, project: &Project, record: &RegionRecord) -> Option<Placed> {
        let reply = record.reply.as_ref()?;
        let text = self.text_now(&self.root.join(&record.region.file));
        let found = record.region.found_in(&text);
        let to_place = ReplyToPlace {
            asked: asked_text(&record.region.text),
            reply: reply.text.clone(),
            kind: ReplyKind::Answer,
            options: None,
            asked_in: asked_in_of(record, &text, found),
            around: found
                .map(|found| around_text(&text, found))
                .unwrap_or_default(),
        };
        let fit = match found {
            Some(_) => self.inline_fit(project, record, &reply.text),
            None => InlineFit::DoesNotFit,
        };
        let deps = self.place_deps(project, record)?;
        let placed = place_reply(&to_place, fit, &origin_of(reply), &deps, &Cancel::default())?;
        self.say_when_jev_cannot_read(placed.jev_window);
        Some(placed.placed)
    }

    /// Whether the answer can be written under its question: the editor applies edits, and
    /// the answer can be a comment in the file.
    fn inline_fit(&self, project: &Project, record: &RegionRecord, reply: &str) -> InlineFit {
        if !self.client.can_apply_edits() {
            return InlineFit::DoesNotFit;
        }
        comment_fit(reply, self.answer_marks(project, record).as_ref())
    }

    /// How an answer is written in the file: as a comment, unless it was asked in prose.
    fn answer_marks(&self, project: &Project, record: &RegionRecord) -> Option<CommentMarks> {
        match record.region.place {
            RegionPlace::Prose => None,
            _ => self
                .syntax(project)
                .comment_marks(Path::new(&record.region.file)),
        }
    }

    fn place_deps(self: &Arc<Self>, project: &Project, record: &RegionRecord) -> Option<PlaceDeps> {
        Some(PlaceDeps {
            decider: (self.cfg.decider)(project, PLACE_VERB),
            ledger: Arc::new(JsonlLedger::for_project(project).ok()?),
            clock: self.cfg.clock.clone(),
            config: lackey_config(project).unwrap_or_default(),
            places: Arc::new(AnswerPlaces {
                server: Arc::clone(self),
                project: project.clone(),
                record: record.clone(),
            }),
        })
    }

    /// *Put inline* and *Move to a note*: the answer moved where the person says, out of where
    /// it was, and a line of `labels.jsonl` saying so.
    pub(super) fn overrule_placement(self: &Arc<Self>, id: &str, to: Placement) {
        let _one_at_a_time = lock(&self.placing);
        let Some((project, record)) = self.record(id) else {
            return self.overrule_task_reply(id, to);
        };
        let Some(reply) = record.reply.as_ref().filter(|_| is_an_answer(&record)) else {
            return;
        };
        let was = reply.placed.as_ref().map(|placed| &placed.place);
        if let Some(ReplyPlace::Inline { written }) = was {
            if to == Placement::Inline {
                return;
            }
            if self.take_out_inline(&project, &record, written) == TakenOut::NotNow {
                return self.client.say(MessageType::WARNING, NOT_MOVED);
            }
        }
        let Some(deps) = self.place_deps(&project, &record) else {
            return;
        };
        let place = write_as(to, &reply.text, &origin_of(reply), &deps);
        let placed = Placed {
            place,
            jev_inline: reply.placed.as_ref().and_then(|placed| placed.jev_inline),
        };
        if let Some(regions) = self.region_store(&project) {
            let _ = label_placement(&record, to, regions.as_ref(), self.cfg.clock.as_ref());
            let _ = regions.put(&[with_placed(&record, Some(placed))]);
        }
        self.publish(&self.root.join(&record.region.file));
    }

    /// *Open the answer*: the note an answer, or a task's reply, was placed in, beside the code.
    pub(super) fn open_answer(&self, id: &str) {
        let Some((_, record)) = self.record(id) else {
            return self.open_task_reply(id);
        };
        let placed = record.reply.and_then(|reply| reply.placed);
        if let Some(ReplyPlace::Note { path }) = placed.map(|placed| placed.place) {
            self.open_note(&self.root.join(path));
        }
    }

    /// An inline answer taken out of the file (*Move to a note*, *Dismiss*): the lines written
    /// under the question, when they are still there as written.
    pub(super) fn take_out_inline(
        &self,
        project: &Project,
        record: &RegionRecord,
        written: &str,
    ) -> TakenOut {
        let asking = |text: &str| record.region.found_in(text);
        self.take_out_under(project, &record.region.file, &asking, written)
    }

    /// The text written under the lines `asking` finds taken out of an open file, when it is
    /// still there as written; what the person changed since stays, as theirs.
    fn take_out_under(
        &self,
        project: &Project,
        file: &str,
        asking: &dyn Fn(&str) -> Option<Span>,
        written: &str,
    ) -> TakenOut {
        let Some((version, text)) = self.client.text_of(&self.root.join(file)) else {
            return TakenOut::NotNow;
        };
        let without = asking(&text).and_then(|found| text_without_block(&text, found.end, written));
        match without.map(|after| self.land_text(project, file, (version, &text), &after)) {
            Some(Landed::Refused) => TakenOut::NotNow,
            Some(Landed::Applied) | None => TakenOut::Done,
        }
    }

    /// The answer written under its question in the open file as one undoable edit; the text
    /// as it went in.
    fn write_under(
        &self,
        project: &Project,
        record: &RegionRecord,
        answer: &str,
    ) -> Option<String> {
        let marks = self.answer_marks(project, record);
        let asking = |text: &str| record.region.found_in(text);
        self.write_under_lines(
            project,
            &record.region.file,
            &asking,
            answer,
            marks.as_ref(),
        )
        .map(|written| written.block)
    }

    /// A text written under the lines `asking` finds in an open file, as one undoable edit;
    /// the text as it went in, and the file's text before and after it.
    fn write_under_lines(
        &self,
        project: &Project,
        file: &str,
        asking: &dyn Fn(&str) -> Option<Span>,
        answer: &str,
        marks: Option<&CommentMarks>,
    ) -> Option<WrittenUnder> {
        let Some((version, text)) = self.client.text_of(&self.root.join(file)) else {
            self.client.say(
                MessageType::WARNING,
                "lackey: open the file to put the answer in it",
            );
            return None;
        };
        let found = asking(&text)?;
        let block = inline_block(&text, found.start, answer, marks);
        let after = text_with_block(&text, found.end, &block);
        match self.land_text(project, file, (version, &text), &after) {
            Landed::Applied => Some(WrittenUnder {
                block,
                before: text,
                after,
            }),
            Landed::Refused => None,
        }
    }

    /// A file's new text sent to the editor as one undoable edit at the version it was made
    /// from, the lines it lands noted as a tool's (so triage leaves them alone); waits up to 10
    /// seconds for the editor to say whether it applied it. Never called on the thread that
    /// reads the editor's messages, which is the one that hears the answer.
    pub(super) fn land_text(
        &self,
        project: &Project,
        file: &str,
        (version, before): (i32, &str),
        after: &str,
    ) -> Landed {
        let editor_path = self.root.join(file);
        let snapshot = Snapshot {
            root: self.root.clone(),
            open: [(
                PathBuf::from(file),
                OpenDocument {
                    editor_path,
                    version,
                    text: before.to_string(),
                },
            )]
            .into(),
        };
        let edits = line_edits(before, after);
        let change = FileChange {
            path: Path::new(file),
            new: false,
            before: Some(before),
            after,
            edits: &edits,
        };
        let (edit, _) = workspace_edit(&[change], &snapshot, NewFiles::LeftOut);
        let (sender, answered) = crossbeam_channel::bounded(1);
        self.client.apply_tool_edit(
            project.state_dir().ok().as_deref(),
            "lackey: place the answer",
            edit,
            move |answer| {
                let _ = sender.send(answer);
            },
        );
        match answered.recv_timeout(APPLIED_WITHIN) {
            Ok(answer) if answer.applied => Landed::Applied,
            _ => Landed::Refused,
        }
    }
}

impl Server {
    /// A task's reply placed where Jev says: under the task's instruction, or in the task's
    /// note opened beside; without Jev's answer it waits on the instruction's line with both
    /// actions. A report is kept with where it is (`Server::task_replies`), so its line says so
    /// and it can be moved or dismissed; a question is kept by the task's record and put up by
    /// `ask_question`. `None` when the project does not open.
    pub(super) fn place_task_reply(self: &Arc<Self>, reply: &TaskReply) -> Option<ReplyPlace> {
        let project = self.project()?;
        let task = reply.task;
        let text = self.text_now(&self.root.join(&task.file));
        let asked_at = instruction_lines(&text, task).unwrap_or(Span {
            start: task.line,
            end: task.line,
        });
        let marks = self.task_marks_of(&project, task);
        let fit = match self.client.can_apply_edits() {
            true => comment_fit(reply.text, marks.as_ref()),
            false => InlineFit::DoesNotFit,
        };
        let to_place = ReplyToPlace {
            asked: asked_text(&task.instruction),
            reply: reply.text.to_string(),
            kind: reply.kind,
            options: reply.options.cloned(),
            asked_in: task_asked_in(task, marks.is_some()),
            around: around_text(&text, asked_at),
        };
        let deps = self.task_place_deps(&project, reply)?;
        let placed = place_reply(
            &to_place,
            fit,
            &task_origin(task),
            &deps,
            &Cancel::default(),
        )?;
        self.say_when_jev_cannot_read(placed.jev_window);
        if reply.kind != ReplyKind::Question {
            self.keep_reply(reply, placed.placed.clone());
        }
        Some(placed.placed.place)
    }

    /// A reply larger than Jev can read waits on its mark, and the person is told why, once a
    /// session.
    fn say_when_jev_cannot_read(&self, jev_window: JevWindow) {
        if jev_window == JevWindow::Exceeded {
            self.client
                .say_once("jev-too-large-reply", MessageType::WARNING, REPLY_TOO_LARGE);
        }
    }

    /// How a task's reply is written in the file it was asked in: as a comment, unless the
    /// instruction is prose (a note, a paragraph of a document) or the language has no
    /// comments.
    pub(super) fn task_marks_of(
        &self,
        project: &Project,
        task: &TaskRecord,
    ) -> Option<CommentMarks> {
        let in_prose = self
            .task_region(project, task)
            .is_some_and(|record| record.region.place == RegionPlace::Prose);
        if is_a_note(&task.file) || in_prose {
            return None;
        }
        self.syntax(project).comment_marks(Path::new(&task.file))
    }

    /// The region a task was started from (*do this*): the one with the instruction's text in
    /// its file, since a region's id is its file and text.
    fn task_region(&self, project: &Project, task: &TaskRecord) -> Option<RegionRecord> {
        self.region_store(project)?
            .get(&region_id(&task.file, &task.instruction))
    }

    pub(super) fn task_place_deps(
        self: &Arc<Self>,
        project: &Project,
        reply: &TaskReply,
    ) -> Option<PlaceDeps> {
        Some(PlaceDeps {
            decider: (self.cfg.decider)(project, PLACE_VERB),
            ledger: Arc::new(JsonlLedger::for_project(project).ok()?),
            clock: self.cfg.clock.clone(),
            config: lackey_config(project).unwrap_or_default(),
            places: Arc::new(TaskPlaces {
                server: Arc::clone(self),
                project: project.clone(),
                task: reply.task.clone(),
                title: reply.title.to_string(),
                kind: reply.kind,
            }),
        })
    }

    /// The reply kept with where it is, and its instruction's line marked.
    fn keep_reply(&self, reply: &TaskReply, placed: Placed) {
        {
            let mut replies = lock(&self.task_replies);
            replies.put += 1;
            let id = format!("{}-reply-{}", reply.task.id, replies.put);
            replies.kept.push(KeptReply {
                id,
                task: reply.task.clone(),
                title: reply.title.to_string(),
                text: reply.text.to_string(),
                placed,
            });
        }
        self.publish(&self.root.join(&reply.task.file));
    }

    /// The kept reply of this id, taken out of the list while it is moved or dismissed, so a
    /// second click on the same action finds nothing to do twice.
    fn kept_reply_taken(&self, id: &str) -> Option<KeptReply> {
        let mut replies = lock(&self.task_replies);
        let at = replies.kept.iter().position(|reply| reply.id == id)?;
        Some(replies.kept.remove(at))
    }

    /// The task's replies kept for a file, each with the line it is marked on now: its
    /// instruction's first line where that is in the text, else the line it was asked at.
    pub(super) fn task_replies_in(&self, path: &Path) -> Vec<(KeptReply, u32)> {
        let kept: Vec<KeptReply> = lock(&self.task_replies)
            .kept
            .iter()
            .filter(|reply| self.root.join(&reply.task.file) == path)
            .cloned()
            .collect();
        let text = self.text_now(path);
        kept.into_iter()
            .map(|reply| {
                let line = instruction_lines(&text, &reply.task)
                    .map_or(reply.task.line, |lines| lines.start);
                (reply, line)
            })
            .collect()
    }

    /// *Put inline* or *Move to a note* on a task's reply, whether Jev placed it or it waits:
    /// moved where the person says, and kept with its new place.
    fn overrule_task_reply(self: &Arc<Self>, id: &str, to: Placement) {
        let Some(kept) = self.kept_reply_taken(id) else {
            return;
        };
        let moved = self
            .project()
            .and_then(|project| self.task_reply_moved(&project, &kept, to));
        let file = self.root.join(&kept.task.file);
        let place = moved.unwrap_or_else(|| kept.placed.place.clone());
        let placed = Placed {
            place,
            jev_inline: kept.placed.jev_inline,
        };
        lock(&self.task_replies)
            .kept
            .push(KeptReply { placed, ..kept });
        self.publish(&file);
    }

    /// Where a task's reply is once moved, with a line of `labels.jsonl` saying the person
    /// moved it; `None` when it stays where it is: it is there already, or its text under the
    /// instruction could not be taken out now (and the person is told).
    fn task_reply_moved(
        self: &Arc<Self>,
        project: &Project,
        kept: &KeptReply,
        to: Placement,
    ) -> Option<ReplyPlace> {
        let there_already = matches!(
            (&kept.placed.place, to),
            (ReplyPlace::Inline { .. }, Placement::Inline)
                | (ReplyPlace::Note { .. }, Placement::NewBuffer)
        );
        if there_already {
            return None;
        }
        if let ReplyPlace::Inline { written } = &kept.placed.place
            && self.take_out_task_reply(project, &kept.task, written) == TakenOut::NotNow
        {
            self.client.say(MessageType::WARNING, NOT_MOVED);
            return None;
        }
        let deps = self.task_place_deps(project, &kept.as_task_reply())?;
        let place = write_as(to, &kept.text, &task_origin(&kept.task), &deps);
        self.label_task_reply(project, kept, to);
        Some(place)
    }

    /// The line of `labels.jsonl` for a task's reply the person moved: the instruction's
    /// region, the reply, and how likely Jev found it inline. A task whose region is no longer
    /// kept leaves no line.
    fn label_task_reply(&self, project: &Project, kept: &KeptReply, person: Placement) {
        let (Some(regions), Some(record)) = (
            self.region_store(project),
            self.task_region(project, &kept.task),
        ) else {
            return;
        };
        let placement = PlacementLabel {
            asked: kept.task.instruction.clone(),
            reply: kept.text.clone(),
            jev_inline: kept.placed.jev_inline,
            person,
        };
        let _ = label_reply_placement(
            &record,
            placement,
            regions.as_ref(),
            self.cfg.clock.as_ref(),
        );
    }

    /// A task's reply taken out from under its instruction, when it is still there as written.
    fn take_out_task_reply(&self, project: &Project, task: &TaskRecord, written: &str) -> TakenOut {
        let asking = |text: &str| instruction_lines(text, task);
        self.take_out_under(project, &task.file, &asking, written)
    }

    /// *Dismiss what lackey said*: a task's reply no longer marked on its instruction's line,
    /// and taken out from under it when it was written there (as an answer's *Dismiss* does).
    pub(super) fn dismiss_task_reply(&self, id: &str) {
        let Some(kept) = self.kept_reply_taken(id) else {
            return;
        };
        let still_written = match (&kept.placed.place, self.project()) {
            (ReplyPlace::Inline { written }, Some(project)) => {
                self.take_out_task_reply(&project, &kept.task, written) == TakenOut::NotNow
            }
            (ReplyPlace::Inline { .. }, None) => true,
            _ => false,
        };
        let file = self.root.join(&kept.task.file);
        if still_written {
            self.client.say(MessageType::WARNING, NOT_MOVED);
            lock(&self.task_replies).kept.push(kept);
        }
        self.publish(&file);
    }

    /// *Open the answer* on a task's reply that is in the task's note.
    fn open_task_reply(&self, id: &str) {
        let note = lock(&self.task_replies)
            .kept
            .iter()
            .find(|reply| reply.id == id)
            .and_then(|reply| match &reply.placed.place {
                ReplyPlace::Note { path } => Some(self.root.join(path)),
                _ => None,
            });
        if let Some(note) = note {
            self.open_note(&note);
        }
    }

    /// A note as the editor has it, when the person typed in it since it was last saved: the
    /// disk no longer says what the buffer does, so a reply is added in the buffer and not
    /// behind it.
    fn unsaved_note(&self, note: &Path) -> Option<(i32, String)> {
        let open = self.client.text_of(note)?;
        let saved = std::fs::read_to_string(note).ok();
        (saved.as_deref() != Some(open.1.as_str())).then_some(open)
    }
}

/// A task's replies, each kept with where it is, and how many were ever kept (each one's id is
/// `<task>-reply-<count>`, never reused). They live as long as the server.
#[derive(Default)]
pub(super) struct TaskReplies {
    pub put: u64,
    pub kept: Vec<KeptReply>,
}

/// A task's reply and where it is: under its instruction, in the task's note, or waiting on the
/// instruction's line (Jev could not place it).
#[derive(Clone)]
pub(super) struct KeptReply {
    pub id: String,
    pub task: TaskRecord,
    pub title: String,
    pub text: String,
    pub placed: Placed,
}

impl KeptReply {
    fn as_task_reply(&self) -> TaskReply<'_> {
        TaskReply {
            task: &self.task,
            title: &self.title,
            text: &self.text,
            kind: ReplyKind::Report,
            options: None,
        }
    }
}

/// A text lackey wrote under lines of an open file: the lines as they went in, and the file's
/// text before and after.
pub(super) struct WrittenUnder {
    block: String,
    before: String,
    after: String,
}

/// Where one task's reply can be written: under its instruction, or in the task's note.
struct TaskPlaces {
    server: Arc<Server>,
    project: Project,
    task: TaskRecord,
    title: String,
    kind: ReplyKind,
}

impl ReplyPlaces for TaskPlaces {
    /// The reply under the instruction. A question goes without its origin line, so the answer
    /// is typed right under it. A running task's look at the file moves to the text with it, so
    /// lackey's lines are not the person's edit to it; and when the agent had seen the text
    /// before them whole, it has seen the text with them whole (`LiveTask::changed_by_lackey`),
    /// so its next `write_file` there may still land.
    fn write_inline(&self, reply: &str, origin: &str) -> Option<String> {
        let marks = self.server.task_marks_of(&self.project, &self.task);
        let asking = |text: &str| instruction_lines(text, &self.task);
        let text = match self.kind {
            ReplyKind::Question => reply.to_string(),
            _ => format!("{reply}\n{origin}"),
        };
        let written = self.server.write_under_lines(
            &self.project,
            &self.task.file,
            &asking,
            &text,
            marks.as_ref(),
        )?;
        // the text with the block, not the editor's: it may not have reported the edit yet
        self.server
            .task_look_moves(&self.task.id, Path::new(&self.task.file), &written.after);
        self.server.lackey_wrote_for_task(
            &self.task.id,
            &self.task.file,
            &written.before,
            &written.after,
        );
        Some(written.block)
    }

    /// The reply added to the task's note. A question goes under a `## lackey asks` heading,
    /// so the answer is what follows it. A note the person has typed in and not saved gets it
    /// in the buffer, as an edit; else the file gets it and the editor reads it again.
    fn write_note(&self, reply: &str, origin: &str) -> Option<String> {
        let notes = NotesDir::for_project(&self.project);
        let path = notes.task_note_path(&self.task);
        let relative = forward_slashes(path.strip_prefix(&self.project.root).ok()?);
        let (title, text) = match self.kind {
            ReplyKind::Question => (
                "lackey asks".to_string(),
                reply
                    .strip_prefix(QUESTION_START)
                    .unwrap_or(reply)
                    .to_string(),
            ),
            _ => (self.title.clone(), format!("{reply}\n\n{origin}")),
        };
        let entry = task_note_entry(&self.task, &title, &text);
        match self.server.unsaved_note(&path) {
            Some((version, typed)) => {
                let after = format!("{}\n\n{entry}\n", typed.trim_end_matches('\n'));
                let landed =
                    self.server
                        .land_text(&self.project, &relative, (version, &typed), &after);
                (landed == Landed::Applied).then_some(())?;
            }
            None => {
                notes.add_task_reply(&self.task, &title, &text).ok()?;
            }
        }
        if self.kind != ReplyKind::Question {
            self.server
                .said_in_the_note(&self.task.id, &relative, &entry);
        }
        self.server.open_note(&path);
        Some(relative)
    }
}

/// Where a task's instruction is in the text now: the run of lines equal to its own (spaces
/// at their ends aside, since the instruction was kept trimmed), nearest the line it was asked
/// at: a copy holding that line first, else the copy whose lines come closest to it.
///
/// Example: an instruction at lines 10-13 asked on line 13, and a pasted copy at 15-18: the
/// first holds line 13, so it is the one.
pub(super) fn instruction_lines(text: &str, task: &TaskRecord) -> Option<Span> {
    let wanted: Vec<&str> = task.instruction.lines().map(str::trim).collect();
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    if wanted.is_empty() || wanted.len() > lines.len() {
        return None;
    }
    (0..=lines.len() - wanted.len())
        .filter(|start| lines[*start..*start + wanted.len()] == wanted[..])
        .min_by_key(|start| {
            let (first, last) = (*start as i64 + 1, (*start + wanted.len()) as i64);
            let line = i64::from(task.line);
            (first - line).max(line - last).max(0)
        })
        .map(|start| Span {
            start: start as u32 + 1,
            end: (start + wanted.len()) as u32,
        })
}

/// Where a task was asked, as Jev is told it: a note, a comment in code, or prose.
fn task_asked_in(task: &TaskRecord, has_comments: bool) -> AskedIn {
    match (is_a_note(&task.file), has_comments) {
        (true, _) => AskedIn::Note,
        (false, true) => AskedIn::CodeComment,
        (false, false) => AskedIn::Prose,
    }
}

fn is_a_note(file: &str) -> bool {
    file.starts_with(&format!("{NOTES_DIR}/"))
}

/// A task's reply's origin line names the task; its cost is the task's, counted at its end.
pub(super) fn task_origin(task: &TaskRecord) -> Origin {
    Origin {
        by: format!("task {}", task.id),
        cost_usd: None,
    }
}

/// Where one answer can be written: under its question, or in a dated note.
struct AnswerPlaces {
    server: Arc<Server>,
    project: Project,
    record: RegionRecord,
}

impl ReplyPlaces for AnswerPlaces {
    fn write_inline(&self, reply: &str, origin: &str) -> Option<String> {
        self.server
            .write_under(&self.project, &self.record, &format!("{reply}\n{origin}"))
    }

    fn write_note(&self, reply: &str, origin: &str) -> Option<String> {
        let clock = &self.server.cfg.clock;
        let day = clock.now().with_timezone(&clock.offset()).date_naive();
        let path = NotesDir::for_project(&self.project)
            .write_reply(
                day,
                &asked_text(&self.record.region.text),
                &format!("{reply}\n\n{origin}"),
            )
            .ok()?;
        self.server.open_note(&path);
        let relative = path.strip_prefix(&self.project.root).ok()?;
        Some(forward_slashes(relative))
    }
}

fn is_an_answer(record: &RegionRecord) -> bool {
    record
        .reply
        .as_ref()
        .is_some_and(|reply| reply.verdict == ReplyVerdict::Answered)
}

/// Whether a record's answer is still to be placed: not dismissed, and nowhere yet.
fn waits_to_be_placed(record: &RegionRecord) -> bool {
    let placed = record
        .reply
        .as_ref()
        .and_then(|reply| reply.placed.as_ref());
    is_an_answer(record) && !record.dismissed && placed.is_none()
}

fn with_placed(record: &RegionRecord, placed: Option<Placed>) -> RegionRecord {
    RegionRecord {
        reply: record.reply.clone().map(|reply| Reply { placed, ..reply }),
        ..record.clone()
    }
}

/// An answer's origin line: the model it was researched on and what it cost.
fn origin_of(reply: &Reply) -> Origin {
    Origin {
        by: ANSWER_MODEL.into(),
        cost_usd: Some(reply.cost_usd),
    }
}

/// Where the question was asked, as Jev is told it. Changed code that is asked about is text
/// inside code that is not a comment of its own, such as a docstring.
fn asked_in_of(record: &RegionRecord, text: &str, found: Option<Span>) -> AskedIn {
    match record.region.place {
        _ if is_a_note(&record.region.file) => AskedIn::Note,
        RegionPlace::Comment => AskedIn::CodeComment,
        RegionPlace::Prose => match found.and_then(|found| section_of(text, found)) {
            Some(section) if section.holds_only_it() => AskedIn::EmptySection,
            _ => AskedIn::Prose,
        },
        RegionPlace::Stub | RegionPlace::Hunk => AskedIn::Docstring,
    }
}

/// The text written under line `start` (from 1) for an answer, at that line's indentation:
/// behind the comment mark on each line, or for a language whose comments close, as one
/// comment around the whole answer; with no comment marks, as a paragraph after a blank line.
///
/// Example: under `    # why slow?` with `#`, the answer `It reads twice.` is the line
/// `    # It reads twice.`; with `<!--` and `-->` it is `    <!-- It reads twice. -->`.
pub(super) fn inline_block(
    text: &str,
    start: u32,
    answer: &str,
    marks: Option<&CommentMarks>,
) -> String {
    let first = text
        .split_inclusive('\n')
        .nth(start as usize - 1)
        .unwrap_or_default();
    let indent: String = first
        .chars()
        .take_while(|c| c.is_whitespace() && *c != '\n')
        .collect();
    let ending = if first.ends_with("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    match marks {
        Some(marks) => answer_as_comment(answer, marks, &indent, ending),
        None => format!("{ending}{answer}{ending}"),
    }
}

/// The text with the block put in after line `end` (from 1).
pub(super) fn text_with_block(text: &str, end: u32, block: &str) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let at = (end as usize).min(lines.len());
    let mut kept: String = lines[..at].concat();
    if !kept.ends_with('\n') && !kept.is_empty() {
        kept.push_str(if text.contains("\r\n") { "\r\n" } else { "\n" });
    }
    kept.push_str(block);
    kept.push_str(&lines[at..].concat());
    kept
}

/// The text with the block that follows line `end` (from 1) taken out; `None` when what
/// follows is not the block (the person changed it).
fn text_without_block(text: &str, end: u32, block: &str) -> Option<String> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let at = (end as usize).min(lines.len());
    let (head, rest) = (lines[..at].concat(), lines[at..].concat());
    let rest = rest.strip_prefix(block)?;
    Some(format!("{head}{rest}"))
}

/// The answer as comment lines at the indentation. A line comment marks each line (a blank
/// line keeps only the mark); a closed comment opens before the first line and closes after
/// the last, the lines between at the indentation.
fn answer_as_comment(answer: &str, marks: &CommentMarks, indent: &str, ending: &str) -> String {
    match &marks.end {
        None => answer
            .lines()
            .map(|line| match line.trim() {
                "" => format!("{indent}{}{ending}", marks.start),
                _ => format!("{indent}{} {line}{ending}", marks.start),
            })
            .collect(),
        Some(_) => {
            let joined = answer
                .lines()
                .map(|line| match line.trim() {
                    "" => String::new(),
                    _ => format!("{indent}{line}"),
                })
                .collect::<Vec<_>>()
                .join(ending);
            format!("{indent}{}{ending}", marks.around(joined.trim_start()))
        }
    }
}

/// What the person is told, once a session, when a reply is larger than Jev can read.
const REPLY_TOO_LARGE: &str = "lackey: a reply is larger than Jev can read, so it waits on its mark; Put inline or Move to a note places it";

#[cfg(test)]
mod tests {
    use super::*;

    fn written_under(
        text: &str,
        start: u32,
        end: u32,
        answer: &str,
        marks: Option<&CommentMarks>,
    ) -> String {
        text_with_block(text, end, &inline_block(text, start, answer, marks))
    }

    #[test]
    fn an_answer_is_written_as_a_comment_at_the_regions_indentation() {
        let text = "def f():\n    # why slow?\n    g()\n";
        assert_eq!(
            written_under(
                text,
                2,
                2,
                "It reads twice.\nSee g.",
                Some(&CommentMarks::line("#"))
            ),
            "def f():\n    # why slow?\n    # It reads twice.\n    # See g.\n    g()\n"
        );
        assert_eq!(
            written_under("Why?\n", 1, 1, "Because.", None),
            "Why?\n\nBecause.\n"
        );
    }

    #[test]
    fn an_answer_in_a_language_whose_comments_close_is_one_comment() {
        let marks = CommentMarks {
            start: "<!--".into(),
            end: Some("-->".into()),
        };
        let text = "  <!-- why? -->\nnext\n";
        assert_eq!(
            written_under(text, 1, 1, "It reads twice.\nSee g.", Some(&marks)),
            "  <!-- why? -->\n  <!-- It reads twice.\n  See g. -->\nnext\n"
        );
        assert_eq!(
            written_under(text, 1, 1, "Once.", Some(&marks)),
            "  <!-- why? -->\n  <!-- Once. -->\nnext\n"
        );
    }

    #[test]
    fn an_inline_answer_comes_out_only_as_it_was_written() {
        let text = "a\n# why?\n# Because.\nb\n";
        assert_eq!(
            text_without_block(text, 2, "# Because.\n").as_deref(),
            Some("a\n# why?\nb\n")
        );
        assert_eq!(text_without_block(text, 2, "# Because!\n"), None);
    }
}
