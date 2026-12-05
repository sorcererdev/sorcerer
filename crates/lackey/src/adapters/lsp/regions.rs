//! Regions in the editor: triage on idle, answers on save, and what the person does with a
//! region (show the code, dismiss, label, do it). Where an answer goes is `placed.rs`'s.

use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use lsp_types::{MessageType, Position, Range};
use serde_json::json;
use sorcerer_core::Cancel;
use sorcerer_core::adapters::jsonl_ledger::JsonlLedger;
use sorcerer_core::domain::fences::Fences;
use sorcerer_core::domain::project::Project;
use sorcerer_lsp::tool_edits::lines_tools_landed;

use crate::adapters::git_session::GitSession;
use crate::adapters::grammar_syntax::GrammarSyntax;
use crate::adapters::json_region_store::JsonRegionStore;
use crate::adapters::state_files::StateFiles;
use crate::domain::budget::TRIAGE_VERB;
use crate::domain::config::{LackeyConfig, lackey_config};
use crate::domain::jev_window::JevWindow;
use crate::domain::placement::ReplyPlace;
use crate::domain::region_record::RegionRecord;
use crate::domain::triage::Kind;
use crate::ports::region_store::RegionStore;
use crate::ports::session_changes::SessionChanges;
use crate::usecases::answer_regions::{AnswerDeps, answer_saved};
use crate::usecases::label_region::{dismiss_region, label_region};
use crate::usecases::triage_regions::{Look, TriageDeps, triage_change};

use super::placed::{NOT_MOVED, TakenOut};
use super::server_state::{Server, lock};
use super::working::LineWatch;

impl Server {
    /// The project's region store.
    pub(super) fn region_store(&self, project: &Project) -> Option<Arc<dyn RegionStore>> {
        let state = StateFiles::for_project(project).ok()?;
        Some(Arc::new(JsonRegionStore::at(
            state.regions(),
            state.labels(),
        )))
    }

    pub(super) fn syntax(&self, project: &Project) -> GrammarSyntax {
        GrammarSyntax {
            languages: project.languages.clone(),
            cache: self.cfg.cache.clone(),
        }
    }

    fn config(project: &Project) -> LackeyConfig {
        lackey_config(project).unwrap_or_default()
    }

    /// Triage of one change, through the use case; a fenced file is never triaged (its text
    /// would reach Jev), and the session's changes Jev reads leave fenced files out.
    pub(super) fn triage(&self, path: &Path, before: &str, after: &str, cancel: &Cancel) {
        let (Some(project), Some(file)) = (self.trusted_project(), self.relative(path)) else {
            return;
        };
        if !self.may_send(path) {
            return;
        }
        let (Some(regions), Ok(ledger)) = (
            self.region_store(&project),
            JsonlLedger::for_project(&project),
        ) else {
            return;
        };
        let session = Fences::for_project(&project).ok().map(|fences| {
            Arc::new(GitSession {
                view: self.cfg.disk_view(&project),
                fences,
            }) as Arc<dyn SessionChanges>
        });
        let deps = TriageDeps {
            syntax: Arc::new(self.syntax(&project)),
            regions,
            decider: (self.cfg.decider)(&project, TRIAGE_VERB),
            session,
            ledger: Arc::new(ledger),
            clock: self.cfg.clock.clone(),
            config: Self::config(&project),
            tasks: self.tasks_now(&project),
        };
        let talk = self.talk_in(path, after);
        let landed_by_tools = project
            .state_dir()
            .map(|state| lines_tools_landed(&state, path, SystemTime::now()))
            .unwrap_or_default();
        let look = Look {
            file: &file,
            before,
            after,
            landed_by_tools: &landed_by_tools,
            talk: &talk,
        };
        if triage_change(&look, &deps, cancel).jev_window == JevWindow::Exceeded {
            self.client.say_once(
                &format!("jev-too-large:{file}"),
                MessageType::WARNING,
                &jev_cannot_read_text(&file),
            );
        }
    }

    /// The saved file's questions answered and claims checked, each shown on its line while
    /// it is worked on; each answer then placed (written under its question, or a note opened
    /// beside, R4), and the file's marks published; a fenced file has none.
    pub(super) fn answer_on_save(self: &Arc<Self>, path: &Path) {
        let (Some(project), Some(file)) = (self.trusted_project(), self.relative(path)) else {
            return;
        };
        if !self.may_send(path) {
            return;
        }
        let (Some(regions), Ok(ledger), Ok(fences)) = (
            self.region_store(&project),
            JsonlLedger::for_project(&project),
            Fences::for_project(&project),
        ) else {
            return;
        };
        let view = self.cfg.disk_view(&project);
        let text = self.text_now(path);
        let watch = LineWatch {
            server: Arc::clone(self),
            path: path.to_path_buf(),
            text: text.clone(),
        };
        let deps = AnswerDeps {
            researcher: (self.cfg.researcher)(&project, view.clone()),
            decider: (self.cfg.decider)(&project, TRIAGE_VERB),
            fences,
            view,
            languages: project.languages.clone(),
            regions,
            ledger: Arc::new(ledger),
            clock: self.cfg.clock.clone(),
            config: Self::config(&project),
            watch: Arc::new(watch),
        };
        let replied = answer_saved(&file, &text, &deps, &Cancel::default());
        self.place_answers(&project, &replied);
        self.publish(path);
    }

    /// The records of a file in the editor now, each with where its text is (from 1).
    pub(super) fn records_found(&self, path: &Path) -> Vec<(RegionRecord, u32, u32)> {
        let (Some(project), Some(file)) = (self.project(), self.relative(path)) else {
            return Vec::new();
        };
        let Some(regions) = self.region_store(&project) else {
            return Vec::new();
        };
        let text = self.text_now(path);
        regions
            .of_file(&file)
            .into_iter()
            .filter_map(|record| {
                let found = record.region.found_in(&text)?;
                Some((record, found.start, found.end))
            })
            .collect()
    }

    /// A record by its id.
    pub(super) fn record(&self, id: &str) -> Option<(Project, RegionRecord)> {
        let project = self.project()?;
        let record = self.region_store(&project)?.get(id)?;
        Some((project, record))
    }

    /// *Show code*: the first place the answer cites.
    pub(super) fn show_code(&self, id: &str) {
        let Some((_, record)) = self.record(id) else {
            return;
        };
        let Some((file, line)) = record
            .reply
            .and_then(|reply| reply.citations.into_iter().next())
        else {
            return;
        };
        let at = Position::new(line.saturating_sub(1), 0);
        self.client
            .show_document(&self.root.join(file), Some(Range { start: at, end: at }));
    }

    /// *Dismiss*: never shown again at this text; an answer written under it is taken out.
    pub(super) fn dismiss(&self, id: &str) {
        let _one_at_a_time = lock(&self.placing);
        let Some((project, record)) = self.record(id) else {
            return self.dismiss_task_reply(id);
        };
        let placed = record
            .reply
            .as_ref()
            .and_then(|reply| reply.placed.as_ref());
        if let Some(ReplyPlace::Inline { written }) = placed.map(|placed| &placed.place)
            && self.take_out_inline(&project, &record, written) == TakenOut::NotNow
        {
            return self.client.say(MessageType::WARNING, NOT_MOVED);
        }
        if let Some(regions) = self.region_store(&project) {
            let _ = dismiss_region(&record, regions.as_ref(), self.cfg.clock.as_ref());
        }
        self.publish(&self.root.join(&record.region.file));
    }

    /// A label: what the person says the regions on a line were; said once.
    pub(super) fn label(&self, ids: &[String], kind: Option<Kind>) {
        for id in ids {
            let Some((project, record)) = self.record(id) else {
                continue;
            };
            if let Some(regions) = self.region_store(&project) {
                let _ = label_region(&record, kind, regions.as_ref(), self.cfg.clock.as_ref());
            }
        }
        let said = kind.map_or("nothing", Kind::word);
        self.client
            .say(MessageType::INFO, &format!("lackey: labelled as {said}"));
    }

    /// Opens a note beside the code (`sorcerer/note`), else over it.
    pub(super) fn open_note(&self, path: &Path) {
        let uri = sorcerer_lsp::uri_of(path);
        if !self
            .client
            .notify_sorcerer("sorcerer/note", json!({ "uri": uri }))
        {
            self.client.show_document(path, None);
        }
    }
}

/// What the person is told, once a session for each file, when the file and the branch's
/// changes (Jev reads both whole, with the region) are larger than Jev can read together.
///
/// Example: `lackey: src/schema.rs and this branch's changes are larger than Jev can read
/// together; no offers in src/schema.rs until one of them is smaller`.
fn jev_cannot_read_text(file: &str) -> String {
    format!(
        "lackey: {file} and this branch's changes are larger than Jev can read together; no offers in {file} until one of them is smaller"
    )
}
