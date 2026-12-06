//! The code lens over a root: two lenses on the line of the root's type, in the file of an
//! aggregate. The first says what to do next on the root (`Aggregate: 2 of 4 done ·
//! Persistence: 2 holes open`, or `Aggregate: checking…` while its check runs); the second,
//! `steps`, opens the root's steps.
//!
//! Both run `spellbook.next`, which the editors handle themselves and the server answers when
//! they do not. The lens carries only the root, so a click after more edits never
//! runs a stale action. The editor is asked to draw the lenses again (`Client::refresh_code_lenses`)
//! when they may have changed: after a save, an apply, and a check starting and ending.

use std::path::{Path, PathBuf};

use lsp_server::ResponseError;
use lsp_types::{CodeLens, CodeLensParams, Command, Position, Range};
use serde_json::{Value, json};
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::domain::project::Project;
use sorcerer_lsp::path_of;

use super::commands::{NEXT, invalid};
use super::project_paths::project_relative;
use super::{Server, lock};
use crate::adapters::generator_dir::project_model_conventions;
use crate::adapters::wiring::Wired;
use crate::domain::next_step::checking_text;
use crate::domain::step_status::{FlowShown, RootStatus};
use crate::usecases::find_aggregates::{RootInFile, is_under_roots, root_in_file};
use crate::usecases::root_status::{IfNoRootInFile, StatusAsked};

impl Server {
    /// `textDocument/codeLens`: in a file that reads as an aggregate, two lenses on the line of
    /// its root's type (the first says what to do next, the second is `steps`); none in any
    /// other file, when spellbook cannot run in the project, or when the root has no next step.
    ///
    /// Example: in `workout.rs`, whose `pub struct Workout` is on line 6, two lenses on row 5
    /// (from 0), the first titled `Aggregate: step 1 of 2 · next: Peek`.
    pub(super) fn code_lenses(&self, params: Value) -> Result<Value, ResponseError> {
        let params: CodeLensParams = serde_json::from_value(params).map_err(invalid)?;
        Ok(json!(self.lenses_in(&params)))
    }

    fn lenses_in(&self, params: &CodeLensParams) -> Vec<CodeLens> {
        let Some(path) = path_of(&params.text_document.uri) else {
            return Vec::new();
        };
        let Ok(project) = (self.cfg.open)(&self.root) else {
            return Vec::new();
        };
        let Some(file) = file_under_roots(&project, &path) else {
            return Vec::new();
        };
        let Ok(wired) = self.wired_from(project) else {
            return Vec::new();
        };
        match self.status_of_root_file(&wired, &file) {
            Some((root, status)) => self.lenses_of(&root, &status),
            None => Vec::new(),
        }
    }

    /// The root a file holds and the status of that root, read from the files as the editor has
    /// them. `None` when `roots` does not match the file, it does not read as one aggregate, or
    /// no status can be made. The file is asked by its path, not the root's name: two features
    /// may share a name, and the status names the one this file holds (`catalog::Exercise`).
    pub(super) fn status_of_root_file(
        &self,
        wired: &Wired,
        file: &Path,
    ) -> Option<(RootInFile, RootStatus)> {
        let conventions = project_model_conventions(&wired.project.root).ok()??;
        let view = self.view_as_edited(wired);
        let root = root_in_file(&view, &wired.shapes, &conventions, file)?.ok()?;
        let asked = StatusAsked {
            root: None,
            file: Some(forward_slashes(file)),
            if_no_root_in_file: IfNoRootInFile::Stop,
        };
        let status = self.status_asked(wired, &asked).ok()?;
        Some((root, status))
    }

    /// The two lenses of a root, or none when its status has no next step.
    fn lenses_of(&self, root: &RootInFile, status: &RootStatus) -> Vec<CodeLens> {
        let (Some(next), Some(menu_value)) = (&status.next, &status.root) else {
            return Vec::new();
        };
        let title = match lock(&self.checking).contains(menu_value) {
            true => checking_text(flow_checked(&status.flows)),
            false => next.text.clone(),
        };
        let row = root.line.saturating_sub(1);
        vec![
            lens_on(row, &title, vec![json!(menu_value)]),
            lens_on(row, "steps", vec![json!(menu_value), json!("status")]),
        ]
    }
}

/// The file's path from the project's root, when the project's `model.toml` matches it with
/// `roots`; `None` in any other file, or in a project without `model.toml`. Cheap, so the
/// project is wired only for a file that may hold a root.
fn file_under_roots(project: &Project, path: &Path) -> Option<PathBuf> {
    let file = project_relative(project, path)?;
    let conventions = project_model_conventions(&project.root).ok()??;
    is_under_roots(&conventions, &file).then_some(file)
}

/// The flow whose check is running: the first flow with a step not done, else the first. A
/// status always has a flow when it has a next step.
fn flow_checked(flows: &[FlowShown]) -> &str {
    let unfinished = flows
        .iter()
        .find(|flow| flow.steps.iter().any(|step| step.status != "done"));
    unfinished
        .or(flows.first())
        .map_or("", |flow| flow.name.as_str())
}

/// A lens at the start of a row that runs `spellbook.next` with these arguments.
fn lens_on(row: u32, title: &str, arguments: Vec<Value>) -> CodeLens {
    let at = Position::new(row, 0);
    CodeLens {
        range: Range::new(at, at),
        command: Some(Command {
            title: title.to_string(),
            command: NEXT.to_string(),
            arguments: Some(arguments),
        }),
        data: None,
    }
}
