//! A plan's changed files landed by the editor: one `workspace/applyEdit` the person can undo
//! (one step per document), each document tied to the version the plan was made against. Only
//! when the editor says it applied the edit are the new files written and the plan recorded.
//!
//! Who lands which file (`split_landing`): the editor lands only the files it has open; the
//! server writes the others to disk, so a file the person never opened is not left as an unsaved
//! buffer the build cannot see. A sync and a generation are split this way; a fix lands every
//! changed file in the editor, tied to the version of the file it fixes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use lsp_types::{
    DocumentChanges, OneOf, OptionalVersionedTextDocumentIdentifier, Position, Range,
    TextDocumentEdit, TextEdit, WorkspaceEdit,
};
use serde_json::Value;
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::ports::view::CodebaseView;
use sorcerer_lsp::{Reply, uri_of};

use super::commands::{FirstHole, stop};
use super::plans::KeptPlan;
use super::project_paths::project_relative;
use super::server_state::Landing;
use super::{Server, lock};
use crate::adapters::wiring::Wired;
use crate::domain::change::TextChange;
use crate::domain::plan::{Plan, PlannedFile};
use crate::ports::workspace::{WriteRefused, write_refused_text};
use crate::usecases::apply_plan::{ChangesLanded, first_changed_file_refused};
use crate::usecases::sync_regions::SYNC_GENERATOR;

/// What an editor that cannot apply edits is told, once: the changed files went to the disk.
pub(super) const CANNOT_EDIT: &str =
    "spellbook: your editor cannot apply edits; changed files were written to disk";

/// The project's files as the editor has them, by their path in a plan: the text of each file
/// it has open (unsaved changes included) or that a fix or a sync landed in and the person has
/// not saved, and the version of each open one. A plan made over these texts can be landed in
/// the open buffers tied to those versions.
pub(super) struct EditorDocuments {
    pub(super) texts: BTreeMap<String, String>,
    versions: BTreeMap<String, i32>,
}

impl EditorDocuments {
    /// The version of each of the plan's files the editor has open, by its path.
    pub(super) fn versions_of(&self, plan: &Plan) -> BTreeMap<String, i32> {
        plan.files
            .iter()
            .filter_map(|file| {
                self.versions
                    .get(&file.path)
                    .map(|version| (file.path.clone(), *version))
            })
            .collect()
    }
}

/// A plan's files by who lands them: the editor (open, with the version the plan read), the
/// disk (not open, and every new file), or nobody (open, but with no version known).
pub(super) struct LandingSplit {
    pub(super) in_editor: Plan,
    pub(super) on_disk: Plan,
    pub(super) left_stale: Plan,
}

impl Server {
    /// A generation's apply: (1) a changed file open in the editor with no version known stops
    /// it, nothing written; (2) a changed file not open that the disk no longer holds as the
    /// plan saw it stops it too, before the editor is asked for anything; (3) with no changed
    /// file open, the whole plan is applied here, its changed files written to disk; (4)
    /// otherwise the open ones land as one edit, each tied to the version the plan read, and
    /// once the editor says yes the rest of the plan is applied here (the files not open
    /// written to disk, the new files written) as one generation.
    ///
    /// Example: a crud whose plan changes six `mod.rs` files, none open, and `app.rs`, open at
    /// version 3, sends an edit of `app.rs` only; the reply's `saved_to_disk` names the six. Had
    /// a formatter rewritten one `mod.rs` since the plan, the reply would be a stop naming it,
    /// and `app.rs` would be left as it was.
    pub(super) fn land_generation(
        self: &Arc<Self>,
        wired: &Wired,
        kept: KeptPlan,
        opens: FirstHole,
        reply: Reply,
    ) {
        let split = self.split_landing(kept.plan.clone(), &kept.versions);
        if let Some(file) = split.left_stale.changed_files().first() {
            return reply.send(Ok(stop(&version_unknown_text(&file.path))));
        }
        let on_disk = &split.on_disk;
        if let Some(refused) =
            first_changed_file_refused(&wired.workspace, on_disk, &ChangesLanded::NotYet)
        {
            return reply.send(Ok(stop(&refused_on_disk_text(&refused))));
        }
        if split.in_editor.changed_files().is_empty() {
            return reply.send(Ok(self.applied(
                wired,
                kept.plan,
                ChangesLanded::NotYet,
                opens,
            )));
        }
        let landed = ChangesLanded::ByTheEditorOnly(paths_the_editor_lands(&split));
        let whole = kept.plan;
        self.send_edit(
            split.in_editor,
            kept.versions,
            move |server, sent, applied| {
                reply.send(Ok(
                    server.generation_landed(sent, applied, whole, landed, opens)
                ));
            },
        );
    }

    /// What a generation's apply says once the editor answered the edit of its open files
    /// (`sent`): a no is a stop naming the file; a yes applies the `whole` plan here, the
    /// `landed` files left to the editor.
    fn generation_landed(
        &self,
        sent: Plan,
        applied: bool,
        whole: Plan,
        landed: ChangesLanded,
        opens: FirstHole,
    ) -> Value {
        if !applied {
            return stop(&changed_since_text(&sent));
        }
        match self.wired_for_commands() {
            Ok(wired) => self.applied(&wired, whole, landed, opens),
            Err(sentence) => stop(&sentence),
        }
    }

    /// Sends the plan's changes as one edit labelled with the fix (or the generator) and answers
    /// the apply when the editor answers: applied, the new files are written, the plan recorded,
    /// the marks published and the first hole opened; refused (the document moved on), nothing
    /// is written and the person is told to fix again.
    pub(super) fn land_in_the_editor(
        self: &Arc<Self>,
        kept: KeptPlan,
        opens: FirstHole,
        reply: Reply,
    ) {
        self.send_edit(kept.plan, kept.versions, move |server, plan, applied| {
            let said = if !applied {
                stop(&changed_since_text(&plan))
            } else {
                match server.wired_for_commands() {
                    Ok(wired) => server.applied(&wired, plan, ChangesLanded::ByTheEditor, opens),
                    Err(sentence) => stop(&sentence),
                }
            };
            reply.send(Ok(said));
        });
    }

    /// Sends the plan's changed files as one edit the editor may undo, each document tied to its
    /// version in `versions` (a file without one carries none). Until the editor answers, and after a yes until each file is saved, the files'
    /// marks are read from the planned text; a no puts them back to the disk's. `answered` runs
    /// with the plan and whether the editor applied it.
    pub(super) fn send_edit(
        self: &Arc<Self>,
        plan: Plan,
        versions: BTreeMap<String, i32>,
        answered: impl FnOnce(&Arc<Server>, Plan, bool) + Send + 'static,
    ) {
        let edit = workspace_edit(&self.root, &plan, &versions);
        let label = edit_label(&plan);
        self.remember_landing(&plan);
        let server = Arc::clone(self);
        let state_dir = self.state_dir();
        self.client
            .apply_tool_edit(state_dir.as_deref(), &label, edit, move |answer| {
                if !answer.applied {
                    server.forget_refused_landing(&plan);
                }
                answered(&server, plan, answer.applied);
            });
    }
}

impl Server {
    /// The project's files as the editor has them now (see [`EditorDocuments`]).
    pub(super) fn editor_documents(&self, wired: &Wired) -> EditorDocuments {
        let open = self.open_documents(wired);
        let mut texts = self.landing_texts();
        texts.extend(
            open.iter()
                .map(|(file, (_, text))| (file.clone(), text.clone())),
        );
        EditorDocuments {
            texts,
            versions: open
                .into_iter()
                .map(|(file, (version, _))| (file, version))
                .collect(),
        }
    }

    /// The project's files the editor has open and the disk still holds, by their path in a
    /// plan: the version and text it last reported. A buffer whose file was deleted is left out,
    /// so the deleted file is not listed by a region.
    fn open_documents(&self, wired: &Wired) -> BTreeMap<String, (i32, String)> {
        self.client
            .open_paths()
            .into_iter()
            .filter_map(|path| {
                let document = self.client.text_of(&path)?;
                let file = project_relative(&wired.project, &path)?;
                wired
                    .view
                    .exists(&file)
                    .then(|| (forward_slashes(&file), document))
            })
            .collect()
    }

    /// Who lands each file of a plan: the editor lands a file it has open whose version the plan
    /// read (so the person can undo, and the editor refuses a buffer that moved on); a file not
    /// open, and every new file, is written to disk; an open file with no version is not
    /// touched. An editor that cannot apply edits has every file written to disk.
    pub(super) fn split_landing(
        &self,
        plan: Plan,
        versions: &BTreeMap<String, i32>,
    ) -> LandingSplit {
        let editor_lands = self.client.can_apply_edits();
        let mut split = LandingSplit {
            in_editor: with_files(&plan, Vec::new()),
            on_disk: with_files(&plan, Vec::new()),
            left_stale: with_files(&plan, Vec::new()),
        };
        for file in plan.files {
            let open = editor_lands && self.client.is_open(&self.root.join(&file.path));
            let lander = match (open, versions.contains_key(&file.path)) {
                (false, _) => &mut split.on_disk,
                (true, true) => &mut split.in_editor,
                (true, false) => &mut split.left_stale,
            };
            lander.files.push(file);
        }
        split
    }

    /// Keeps the text the plan leaves in each changed file, so a file the editor opens to land
    /// the edit is marked from it, not from the disk.
    fn remember_landing(&self, plan: &Plan) {
        let mut landing = lock(&self.landing);
        for file in plan.changed_files() {
            landing.insert(
                self.root.join(&file.path),
                Landing {
                    file: file.path.clone(),
                    text: file.text.clone(),
                },
            );
        }
    }

    /// The editor refused the edit: the changed files are the disk's again, and those open in
    /// the editor are marked from it.
    fn forget_refused_landing(&self, plan: &Plan) {
        let paths: Vec<_> = plan
            .changed_files()
            .into_iter()
            .map(|file| self.root.join(&file.path))
            .collect();
        lock(&self.landing).retain(|path, _| !paths.contains(path));
        let open: Vec<_> = paths
            .into_iter()
            .filter(|path| lock(&self.published).contains_key(path))
            .collect();
        for path in open {
            self.republish(&path);
        }
    }
}

/// The plan with only these of its files.
fn with_files(plan: &Plan, files: Vec<PlannedFile>) -> Plan {
    Plan {
        files,
        ..plan.clone()
    }
}

/// The edit that lands a plan's changed files: one document edit per file, in the plan's order.
/// A file with a version (a fix's own file, an open region file of a sync) carries it, so the
/// editor refuses it if the person typed since; the other files carry none.
fn workspace_edit(root: &Path, plan: &Plan, versions: &BTreeMap<String, i32>) -> WorkspaceEdit {
    let documents = plan
        .changed_files()
        .into_iter()
        .map(|file| TextDocumentEdit {
            text_document: OptionalVersionedTextDocumentIdentifier {
                uri: uri_of(&root.join(&file.path)),
                version: versions.get(&file.path).copied(),
            },
            edits: text_edits(file).into_iter().map(OneOf::Left).collect(),
        })
        .collect();
    WorkspaceEdit {
        document_changes: Some(DocumentChanges::Edits(documents)),
        ..WorkspaceEdit::default()
    }
}

/// A changed file's changes as text edits over the file as the plan saw it.
fn text_edits(file: &PlannedFile) -> Vec<TextEdit> {
    file.changes
        .iter()
        .map(|change| text_edit(&file.before, change))
        .collect()
}

/// One whole-line change as a text edit. Its rows become line starts (column 0, which is the
/// same in UTF-16), except past the last line of a text that does not end with a line ending:
/// there the edit starts at the end of that last line and puts the line ending first, as
/// `apply_changes` does.
///
/// Example: in `a\nb` (no line ending at the end), inserting `c\n` at row 2 is the edit at
/// 1:1..1:1 with the text `\nc\n`.
fn text_edit(before: &str, change: &TextChange) -> TextEdit {
    let rows: Vec<&str> = before.split_inclusive('\n').collect();
    let open_last_row = rows.last().filter(|row| !row.ends_with('\n'));
    let position = |row: usize| match open_last_row {
        Some(last) if row >= rows.len() => Position::new(
            u32::try_from(rows.len() - 1).unwrap_or(u32::MAX),
            u32::try_from(last.encode_utf16().count()).unwrap_or(u32::MAX),
        ),
        _ => Position::new(u32::try_from(row).unwrap_or(u32::MAX), 0),
    };
    let new_text = match open_last_row {
        Some(_) if change.from_row >= rows.len() => {
            let ending = if before.contains("\r\n") {
                "\r\n"
            } else {
                "\n"
            };
            format!("{ending}{}", change.new)
        }
        _ => change.new.clone(),
    };
    TextEdit {
        range: Range::new(position(change.from_row), position(change.to_row)),
        new_text,
    }
}

/// The label the editor may show for the edit (in its undo history, say).
///
/// Example: `spellbook: Use a port the service has`; for a `new` plan, `spellbook: command`;
/// for a sync, `spellbook: sync region modules`.
fn edit_label(plan: &Plan) -> String {
    if plan.generator == SYNC_GENERATOR {
        return sync_label(plan);
    }
    let named = plan
        .fix
        .as_ref()
        .map_or(plan.generator.as_str(), |fix| fix.label.as_str());
    format!("spellbook: {named}")
}

/// A sync's label: `spellbook: sync region modules`, `spellbook: write workout_rows.rs again`,
/// or both joined by `; `.
fn sync_label(plan: &Plan) -> String {
    let regions = region_names(plan);
    let owned: Vec<&str> = plan
        .files
        .iter()
        .filter(|file| file.owned.is_some())
        .map(|file| file_name(&file.path))
        .collect();
    let parts: Vec<String> = [
        (!regions.is_empty()).then(|| format!("sync region {}", regions.join(", "))),
        (!owned.is_empty()).then(|| format!("write {} again", owned.join(", "))),
    ]
    .into_iter()
    .flatten()
    .collect();
    format!("spellbook: {}", parts.join("; "))
}

/// The last part of a path: the file's own name.
pub(super) fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The regions a plan rewrites, each named once, in the order the plan first meets them.
pub(super) fn region_names(plan: &Plan) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for name in plan
        .files
        .iter()
        .filter_map(|file| file.region.as_deref())
        .flat_map(|regions| regions.split(", "))
    {
        if !names.iter().any(|known| known == name) {
            names.push(name.to_string());
        }
    }
    names
}

/// The changed files the editor lands: those it has open with the version the plan read.
fn paths_the_editor_lands(split: &LandingSplit) -> BTreeSet<String> {
    split
        .in_editor
        .changed_files()
        .iter()
        .map(|file| file.path.clone())
        .collect()
}

/// What an apply stopped before anything landed is told: the file not open that cannot be
/// written, and why.
///
/// Example: `mod.rs changed since the plan; nothing was applied: plan it again`.
fn refused_on_disk_text((path, refused): &(String, WriteRefused)) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match refused {
        WriteRefused::Changed => {
            format!("{name} changed since the plan; nothing was applied: plan it again")
        }
        other => format!(
            "{name} cannot be written: {}; nothing was applied",
            write_refused_text(other)
        ),
    }
}

/// What a generation's apply is told when a file it changes is open in the editor but the plan
/// did not read its version (it was opened after the plan was made).
///
/// Example: `app.rs is open but the plan did not read it; nothing was applied: plan it again`.
fn version_unknown_text(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    format!("{name} is open but the plan did not read it; nothing was applied: plan it again")
}

/// What a refused edit is told: the file (the fix's, else the first changed one) changed since
/// the plan, and nothing was applied.
///
/// Example: `close_table.py changed since the plan; nothing was applied: fix again`.
pub(super) fn changed_since_text(plan: &Plan) -> String {
    let path = plan
        .fix
        .as_ref()
        .map(|fix| fix.file.clone())
        .or_else(|| plan.changed_files().first().map(|file| file.path.clone()));
    let name = path
        .as_deref()
        .map(|path| path.rsplit('/').next().unwrap_or(path).to_string())
        .unwrap_or_default();
    let again = if plan.fix.is_some() {
        "fix again"
    } else {
        "plan it again"
    };
    format!("{name} changed since the plan; nothing was applied: {again}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::change::changes_between;

    /// The text with one file's edits made, the ranges counted in the text as it was.
    fn made(before: &str, after: &str) -> String {
        let offset = |position: Position| {
            before
                .split_inclusive('\n')
                .take(position.line as usize)
                .map(str::len)
                .sum::<usize>()
                + position.character as usize
        };
        let mut edits: Vec<TextEdit> = changes_between(before, after)
            .iter()
            .map(|change| text_edit(before, change))
            .collect();
        edits.sort_by_key(|edit| std::cmp::Reverse(edit.range.start));
        let mut text = before.to_string();
        for edit in edits {
            text.replace_range(
                offset(edit.range.start)..offset(edit.range.end),
                &edit.new_text,
            );
        }
        text
    }

    #[test]
    fn the_edits_turn_the_text_into_the_planned_one() {
        for (before, after) in [
            ("a\nb\nc\n", "a\nB\nc\nd\n"),
            ("a\nb\n", "z\na\nb\n"),
            ("a\nb", "a\nb\nc\n"),
            ("a\nb", "a\nc\n"),
            ("a\r\nb\r\n", "a\r\nc\r\nb\r\n"),
            ("", "a\n"),
        ] {
            assert_eq!(made(before, after), after, "{before:?} to {after:?}");
        }
    }

    #[test]
    fn an_insertion_past_an_open_last_line_puts_the_line_ending_first() {
        let change = TextChange {
            from_row: 2,
            to_row: 2,
            old: String::new(),
            new: "c\n".into(),
        };
        let edit = text_edit("a\nb", &change);
        assert_eq!(
            edit.range,
            Range::new(Position::new(1, 1), Position::new(1, 1))
        );
        assert_eq!(edit.new_text, "\nc\n");
    }
}
