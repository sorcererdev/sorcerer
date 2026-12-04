//! Placed replies in the editor: an answer placed once its question is saved (written under the
//! question with its origin line, or a dated note opened beside the code, R4), the overrule
//! actions (*Put inline*, *Move to a note*), and an inline answer taken out again; a task's
//! reply (a `note`, its final text) placed under its instruction or in the task's note, or
//! waiting on the instruction's line when Jev cannot be asked (R6).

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

use crate::adapters::notes_dir::NotesDir;
use crate::domain::config::lackey_config;
use crate::domain::log_text::asked_text;
use crate::domain::placement::{
    AskedIn, InlineFit, PLACE_VERB, Placed, Placement, ReplyKind, ReplyPlace, ReplyToPlace,
    comment_fit,
};
use crate::domain::region::RegionPlace;
use crate::domain::region_record::{RegionRecord, Reply, ReplyVerdict};
use crate::domain::task::TaskRecord;
use crate::domain::triage_context::{around_text, section_of};
use crate::ports::editor::TaskReply;
use crate::ports::reply_places::ReplyPlaces;
use crate::ports::syntax::Syntax;
use crate::usecases::answer_regions::ANSWER_MODEL;
use crate::usecases::label_region::label_placement;
use crate::usecases::place_reply::{Origin, PlaceDeps, place_reply, write_as};

use super::server_state::{Server, lock};

impl Server {
    /// The answers replied on save, each placed where Jev says and kept with where it went;
    /// verdicts on claims stay on their marks.
    pub(super) fn place_answers(self: &Arc<Self>, project: &Project, replied: &[RegionRecord]) {
        let Some(regions) = self.region_store(project) else {
            return;
        };
        for record in replied.iter().filter(|record| is_an_answer(record)) {
            let placed = self.place_answer(project, record);
            let _ = regions.put(&[with_placed(record, placed)]);
        }
    }

    /// One answer placed: Jev asked what it is and where it was asked, then written there.
    fn place_answer(self: &Arc<Self>, project: &Project, record: &RegionRecord) -> Option<Placed> {
        let reply = record.reply.as_ref()?;
        let text = self.text_now(&self.root.join(&record.region.file));
        let found = record.region.found_in(&text)?;
        let to_place = ReplyToPlace {
            asked: asked_text(&record.region.text),
            reply: reply.text.clone(),
            kind: ReplyKind::Answer,
            options: None,
            asked_in: asked_in_of(record, &text, found),
            around: around_text(&text, found),
        };
        let fit = self.inline_fit(project, record, &reply.text);
        let deps = self.place_deps(project, record)?;
        place_reply(&to_place, fit, &origin_of(reply), &deps, &Cancel::default())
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
        let Some((project, record)) = self.record(id) else {
            return self.place_waiting_reply(id, to);
        };
        let Some(reply) = record.reply.as_ref().filter(|_| is_an_answer(&record)) else {
            return;
        };
        let was = reply.placed.as_ref().map(|placed| &placed.place);
        if let Some(ReplyPlace::Inline { written }) = was {
            if to == Placement::Inline {
                return;
            }
            self.take_out_inline(&project, &record, written);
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

    /// *Open the answer*: the note an answer was placed in, beside the code.
    pub(super) fn open_answer(&self, id: &str) {
        let Some((_, record)) = self.record(id) else {
            return;
        };
        let placed = record.reply.and_then(|reply| reply.placed);
        if let Some(ReplyPlace::Note { path }) = placed.map(|placed| placed.place) {
            self.open_note(&self.root.join(path));
        }
    }

    /// An inline answer taken out of the file (*Move to a note*, *Dismiss*): the lines written
    /// under the question, when they are still there as written.
    pub(super) fn take_out_inline(&self, project: &Project, record: &RegionRecord, written: &str) {
        let path = self.root.join(&record.region.file);
        let Some((version, text)) = self.client.text_of(&path) else {
            return;
        };
        let Some(found) = record.region.found_in(&text) else {
            return;
        };
        if let Some(after) = text_without_block(&text, found.end, written) {
            self.land_text(project, &record.region.file, (version, &text), &after);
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
    }

    /// A text written under the lines `asking` finds in an open file, as one undoable edit;
    /// the text as it went in.
    fn write_under_lines(
        &self,
        project: &Project,
        file: &str,
        asking: &dyn Fn(&str) -> Option<Span>,
        answer: &str,
        marks: Option<&CommentMarks>,
    ) -> Option<String> {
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
        self.land_text(project, file, (version, &text), &after);
        Some(block)
    }

    /// A file's new text sent to the editor as one undoable edit, the lines it lands noted as a
    /// tool's (so triage leaves them alone).
    fn land_text(
        &self,
        project: &Project,
        file: &str,
        (version, before): (i32, &str),
        after: &str,
    ) {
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
        self.client.apply_tool_edit(
            project.state_dir().ok().as_deref(),
            "lackey: place the answer",
            edit,
            |_| {},
        );
    }
}

impl Server {
    /// A task's reply placed where Jev says: under the task's instruction, or in the task's
    /// note opened beside; without Jev's answer it waits on the instruction's line with both
    /// actions. `None` when the project does not open.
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
            options: None,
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
        if placed.place == ReplyPlace::WaitsOnItsMark {
            self.keep_waiting(reply);
        }
        Some(placed.place)
    }

    /// How a task's reply is written in the file it was asked in: as a comment, unless the
    /// file is a note or its language has no comments.
    fn task_marks_of(&self, project: &Project, task: &TaskRecord) -> Option<CommentMarks> {
        if is_a_note(&task.file) {
            return None;
        }
        self.syntax(project).comment_marks(Path::new(&task.file))
    }

    fn task_place_deps(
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
            }),
        })
    }

    /// The reply kept on its instruction's line until the person places it.
    fn keep_waiting(&self, reply: &TaskReply) {
        {
            let mut replies = lock(&self.replies_waiting);
            replies.put += 1;
            let id = format!("{}-reply-{}", reply.task.id, replies.put);
            replies.waiting.push(WaitingReply {
                id,
                task: reply.task.clone(),
                title: reply.title.to_string(),
                text: reply.text.to_string(),
            });
        }
        self.publish(&self.root.join(&reply.task.file));
    }

    /// *Put inline* or *Move to a note* on a task's reply that waits: written there, and its
    /// mark gone.
    fn place_waiting_reply(self: &Arc<Self>, id: &str, to: Placement) {
        let waiting = {
            let mut replies = lock(&self.replies_waiting);
            let at = replies.waiting.iter().position(|reply| reply.id == id);
            at.map(|at| replies.waiting.remove(at))
        };
        let (Some(waiting), Some(project)) = (waiting, self.project()) else {
            return;
        };
        let reply = TaskReply {
            task: &waiting.task,
            title: &waiting.title,
            text: &waiting.text,
            kind: ReplyKind::Report,
        };
        if let Some(deps) = self.task_place_deps(&project, &reply) {
            write_as(to, &waiting.text, &task_origin(&waiting.task), &deps);
        }
        self.publish(&self.root.join(&waiting.task.file));
    }
}

/// A task's replies that wait on their instruction's line, and how many were ever put (each
/// one's id is `<task>-reply-<count>`, never reused).
#[derive(Default)]
pub(super) struct RepliesWaiting {
    pub put: u64,
    pub waiting: Vec<WaitingReply>,
}

/// A task's reply Jev could not place.
pub(super) struct WaitingReply {
    pub id: String,
    pub task: TaskRecord,
    pub title: String,
    pub text: String,
}

/// Where one task's reply can be written: under its instruction, or in the task's note.
struct TaskPlaces {
    server: Arc<Server>,
    project: Project,
    task: TaskRecord,
    title: String,
}

impl ReplyPlaces for TaskPlaces {
    fn write_inline(&self, reply: &str, origin: &str) -> Option<String> {
        let marks = self.server.task_marks_of(&self.project, &self.task);
        let asking = |text: &str| instruction_lines(text, &self.task);
        self.server.write_under_lines(
            &self.project,
            &self.task.file,
            &asking,
            &format!("{reply}\n{origin}"),
            marks.as_ref(),
        )
    }

    fn write_note(&self, reply: &str, origin: &str) -> Option<String> {
        let path = NotesDir::for_project(&self.project)
            .add_task_reply(&self.task, &self.title, &format!("{reply}\n\n{origin}"))
            .ok()?;
        self.server.open_note(&path);
        let relative = path.strip_prefix(&self.project.root).ok()?;
        Some(forward_slashes(relative))
    }
}

/// Where a task's instruction is in the text now: the run of lines equal to its own (spaces
/// at their ends aside, since the instruction was kept trimmed), nearest the line it was asked
/// at.
fn instruction_lines(text: &str, task: &TaskRecord) -> Option<Span> {
    let wanted: Vec<&str> = task.instruction.lines().map(str::trim).collect();
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    if wanted.is_empty() || wanted.len() > lines.len() {
        return None;
    }
    (0..=lines.len() - wanted.len())
        .filter(|start| lines[*start..*start + wanted.len()] == wanted[..])
        .min_by_key(|start| (*start as i64 + 1 - i64::from(task.line)).abs())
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
fn task_origin(task: &TaskRecord) -> Origin {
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
fn asked_in_of(record: &RegionRecord, text: &str, found: Span) -> AskedIn {
    match record.region.place {
        _ if is_a_note(&record.region.file) => AskedIn::Note,
        RegionPlace::Comment => AskedIn::CodeComment,
        RegionPlace::Prose => match section_of(text, found) {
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
