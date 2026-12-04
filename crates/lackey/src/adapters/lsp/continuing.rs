//! What triage is told of the tasks (design 2.6, R12), and the two actions it leads to:
//!
//! - the tasks as they stand and the question one waits on (`tasks_now`), so triage can ask
//!   whether a new instruction continues a finished task and whether text written elsewhere
//!   answers the open question;
//! - the lines of each question and the answer typed under it (`talk_in`), which triage never
//!   reads: that answer is the question's by the rule of position;
//! - *send this as your answer*, which sends a region Jev took for the answer; never unasked.
//!
//! *Do this · continues "…"* itself is `tasks.rs`'s (`continue_region`).

use std::path::Path;
use std::sync::Arc;

use lsp_types::MessageType;
use sorcerer_core::domain::project::Project;
use sorcerer_core::domain::unit::Span;

use crate::adapters::jsonl_task_store::JsonlTaskStore;
use crate::adapters::state_files::StateFiles;
use crate::domain::continuing::{AnswersQuestion, WaitingQuestion};
use crate::domain::region_record::RegionRecord;
use crate::ports::task_store::TaskStore;
use crate::usecases::triage_regions::TasksNow;

use super::asks::PendingAsk;
use super::server_state::{Server, lock};

impl Server {
    /// The tasks as they stand, and the question the latest of them waits on, for triage.
    pub(super) fn tasks_now(&self, project: &Project) -> TasksNow {
        let tasks = StateFiles::for_project(project)
            .ok()
            .and_then(|state| JsonlTaskStore::at(state.tasks()).read().ok())
            .map(|rows| rows.tasks)
            .unwrap_or_default();
        let waiting = self
            .open_questions()
            .last()
            .and_then(|pending| self.waiting_question(pending));
        TasksNow { tasks, waiting }
    }

    /// An open question as triage sees it: its text, its file and its first line.
    fn waiting_question(&self, pending: &PendingAsk) -> Option<WaitingQuestion> {
        let path = self.question_file(pending);
        let line = self
            .question_lines(pending, &self.text_now(&path))
            .map_or(pending.task.line, |lines| lines.start);
        Some(WaitingQuestion {
            id: pending.question.id.clone(),
            text: pending.question.text.clone(),
            file: self.relative(&path)?,
            line,
        })
    }

    /// The lines in this text of `path` that are a question of the agent's or the answer typed
    /// under it, open or already sent: what is typed there is never a new region of the
    /// person's.
    pub(super) fn talk_in(&self, path: &Path, text: &str) -> Vec<Span> {
        let questions: Vec<PendingAsk> = lock(&self.questions).clone();
        questions
            .iter()
            .filter(|pending| self.question_file(pending) == path)
            .flat_map(|pending| {
                let asked = self.question_lines(pending, text);
                let answered = self.typed_answer_in(pending, text).map(|typed| typed.lines);
                asked.into_iter().chain(answered)
            })
            .collect()
    }

    /// What Jev said of a region that answers a question still open: its answer is offered.
    pub(super) fn answer_it_offers(&self, record: &RegionRecord) -> Option<AnswersQuestion> {
        let answers = record.triaged.answers.as_ref()?;
        let open = self
            .open_questions()
            .iter()
            .any(|pending| pending.question.id == answers.question);
        (open && answers.is_the_answer() && !record.dismissed).then(|| answers.clone())
    }

    /// *Send this as your answer*: the region's text sent as the answer to the open question
    /// Jev took it for, as *send this answer* sends one typed under the question.
    pub(super) fn send_region_as_answer(self: &Arc<Self>, region: &str, question: &str) {
        let Some((_, record)) = self.record(region) else {
            return;
        };
        if !self
            .open_questions()
            .iter()
            .any(|pending| pending.question.id == question)
        {
            return self.client.say(MessageType::INFO, QUESTION_CLOSED);
        }
        self.answer_question(question, record.region.text.trim());
    }
}

/// What the person is told when the question a region answers is no longer open.
const QUESTION_CLOSED: &str = "lackey: that question is no longer open; nothing was sent";
