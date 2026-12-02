//! Owned files and regions kept as the person saves: a save that makes a region's block stale
//! (a file written, a file deleted) or an owned file differ from its template (the root
//! changed, the file itself edited by hand) is followed by the sync, a file the editor has open
//! changed through one edit the person can undo (tied to the version the editor last
//! reported), any other written to disk, each said in a line. An owned file the sync leaves (its
//! root does not read, its record is stale) is said once, not at every save. A sync applied
//! from the editor's plan (`spellbook.apply`) follows the same split (`split_landing` in
//! `landing.rs`). `[spellbook] sync_on_save = false` leaves them for their findings.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lsp_types::MessageType;
use sorcerer_core::domain::fnv::fnv64_hex;
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::ports::view::CodebaseView;

use super::landing::file_name;
use super::project_paths::project_relative;
use super::{Server, lock};
use crate::adapters::wiring::Wired;
use crate::domain::config::spellbook_config;
use crate::domain::plan::{FileStatus, Plan, PlanStop, PlannedFile, plan_stop_text};
use crate::ports::workspace::write_refused_text;
use crate::usecases::apply_plan::{AppliedGeneration, ChangesLanded, apply_plan};
use crate::usecases::plan_generation::PlanDeps;
use crate::usecases::planned_view::PlannedView;
use crate::usecases::sync_owned::OwnedLeft;
use crate::usecases::sync_regions::{SyncMode, instances, plan_sync};

/// A sync planned over the project as the editor has it, and the version of each open document
/// it read, by its path in the plan.
pub(super) struct EditorSync {
    pub(super) plan: Plan,
    pub(super) versions: BTreeMap<String, i32>,
    /// See [`crate::usecases::sync_regions::SyncPlan::keeps_nothing`].
    pub(super) keeps_nothing: bool,
    /// The owned files the sync leaves as they are, and why.
    pub(super) left: Vec<OwnedLeft>,
}

impl Server {
    /// Syncs the owned files and regions after a save of `saved`: (1) nothing where spellbook
    /// may not run (not trusted, turned off); (2) the sync planned over the files as the editor
    /// has them (an open file's text and version as the editor last reported them); (3) a plan
    /// that cannot be made (broken markers, a `regions.toml` or `owned.toml` that does not load)
    /// is said once; (4) each owned file left (its root does not read, its record is stale) is
    /// said once; (5) with `sync_on_save` off, the files out of date are said once and left for
    /// their findings; (6) otherwise each file the editor has open lands as an edit tied to its
    /// version, each other one is written to disk, and an open one whose version is not known
    /// is left for its finding. An owned file whose buffer has unsaved changes is never written
    /// over: it is left, and said. The saved file itself, when spellbook owns it, is said as
    /// written again, with what to change instead.
    ///
    /// Example: saving a new `commands/close_table.rs` in bistro-rs, with `commands/mod.rs` not
    /// open, writes `pub mod close_table;` into its block and says `spellbook: synced region
    /// modules in src/booking/commands/mod.rs (+1 −0)`.
    pub(super) fn sync_on_save(self: &Arc<Self>, saved: &Path) {
        let Ok(wired) = self.wired_for_commands() else {
            return;
        };
        let sync = match self.sync_planned(&wired, &SyncMode::Refresh) {
            Ok(sync) => sync,
            Err(stop) => return self.say_regions_cannot_sync(&stop),
        };
        self.say_owned_left(&sync.left);
        if sync.plan.files.is_empty() {
            return;
        }
        if !sync_on_save_wanted(&wired) {
            return self.say_out_of_date(&sync.plan);
        }
        let (plan, unsaved) = without_unsaved_owned_files(&wired, sync.plan);
        self.say_unsaved(&unsaved);
        if plan.files.is_empty() {
            return;
        }
        let saved = project_relative(&wired.project, saved).map(|file| forward_slashes(&file));
        let split = self.split_landing(plan, &sync.versions);
        self.say_left_stale(&split.left_stale);
        self.say_written(self.write_region_files(&wired, split.on_disk), &saved);
        self.land_in_open_files(split.in_editor, sync.versions, saved);
    }

    /// A sync planned over the project as the editor has it: a file the editor has open is read
    /// from the text it last reported (unsaved changes included), and a file a fix or a sync
    /// landed in and the person has not saved from the text the plan left in it, so a block is
    /// never planned twice nor against text the buffer no longer holds.
    pub(super) fn sync_planned(
        &self,
        wired: &Wired,
        mode: &SyncMode,
    ) -> Result<EditorSync, PlanStop> {
        let documents = self.editor_documents(wired);
        let view = PlannedView::new(&wired.view, documents.texts.clone());
        let deps = PlanDeps {
            view: &view,
            ..wired.plan_deps()
        };
        let planned = plan_sync(&deps, mode)?;
        let keeps_nothing = planned.keeps_nothing();
        let plan = planned.plan;
        let versions = documents.versions_of(&plan);
        Ok(EditorSync {
            plan,
            versions,
            keeps_nothing,
            left: planned.left,
        })
    }

    /// Publishes again the marks of every open file a region keeps, other than `saved`: a file
    /// written or deleted can make another file's block stale or fresh.
    pub(super) fn republish_region_files(&self, saved: &Path) {
        let Ok(wired) = self.wired_for_commands() else {
            return;
        };
        let Ok(regions) = &wired.regions else {
            return;
        };
        let region_files: BTreeSet<String> = instances(&wired.view, regions)
            .into_iter()
            .map(|instance| instance.file)
            .collect();
        let open: Vec<PathBuf> = lock(&self.published)
            .keys()
            .filter(|path| path.as_path() != saved)
            .filter(|path| {
                project_relative(&wired.project, path)
                    .is_some_and(|file| region_files.contains(&forward_slashes(&file)))
            })
            .cloned()
            .collect();
        for path in open {
            self.republish(&path);
        }
    }

    /// Writes the region files the editor does not have open, each only onto the text the plan
    /// saw; `None` for no files, or a plan that could not be recorded (logged).
    pub(super) fn write_region_files(
        &self,
        wired: &Wired,
        plan: Plan,
    ) -> Option<AppliedGeneration> {
        if plan.files.is_empty() {
            return None;
        }
        match apply_plan(&wired.apply_deps(), plan, ChangesLanded::NotYet) {
            Ok(applied) => Some(applied),
            Err(e) => {
                self.client
                    .log(&format!("spellbook: the sync was not written: {e:#}"));
                None
            }
        }
    }

    /// Says each file written to disk synced, or why it was not.
    fn say_written(&self, applied: Option<AppliedGeneration>, saved: &Option<String>) {
        let Some(applied) = applied else {
            return;
        };
        for file in &applied.plan.files {
            if applied.changed.contains(&file.path) || applied.written.contains(&file.path) {
                self.say_line(&synced_text(file, saved));
            } else if let Some((_, why)) = &applied.refused {
                self.say_line(&not_synced_text(file, &write_refused_text(why)));
            }
        }
    }

    /// Says each open file the sync left alone because its version is not known.
    fn say_left_stale(&self, plan: &Plan) {
        for file in &plan.files {
            self.say_line(&not_synced_text(
                file,
                "its version in the editor is not known",
            ));
        }
    }

    /// Sends the region files the editor has open as one edit, each tied to the version the plan
    /// read; once it is applied the sync is recorded and each file said; refused (the buffer
    /// moved on), each file is said not synced, and its finding stays.
    fn land_in_open_files(
        self: &Arc<Self>,
        plan: Plan,
        versions: BTreeMap<String, i32>,
        saved: Option<String>,
    ) {
        if plan.files.is_empty() {
            return;
        }
        self.send_edit(plan, versions, move |server, plan, applied| {
            if !applied {
                for file in &plan.files {
                    server.say_line(&not_synced_text(file, "the editor refused the edit"));
                }
                return;
            }
            let paths: Vec<PathBuf> = plan
                .files
                .iter()
                .map(|f| server.root.join(&f.path))
                .collect();
            for file in &plan.files {
                server.say_line(&synced_text(file, &saved));
            }
            server.record_landed_sync(plan);
            for path in paths {
                server.republish(&path);
            }
        });
    }

    /// The record of a sync the editor landed; the files are the editor's buffers to save.
    pub(super) fn record_landed_sync(&self, plan: Plan) -> Vec<String> {
        let recorded = self.wired_for_commands().and_then(|wired| {
            apply_plan(&wired.apply_deps(), plan, ChangesLanded::ByTheEditor)
                .map(|applied| applied.changed)
                .map_err(|e| format!("{e:#}"))
        });
        recorded.unwrap_or_else(|why| {
            self.client
                .log(&format!("spellbook: the sync was not recorded: {why}"));
            Vec::new()
        })
    }

    fn say_regions_cannot_sync(&self, stop: &PlanStop) {
        self.client.say_once(
            "regions-cannot-sync",
            MessageType::WARNING,
            &format!("spellbook: {}", plan_stop_text(stop)),
        );
    }

    /// Says each owned file the sync leaves, once for each reason: a root half typed is said
    /// at the first save, not at every one.
    fn say_owned_left(&self, left: &[OwnedLeft]) {
        for file in left {
            let text = file.text();
            self.client.say_once(
                &format!("owned-left {} {text}", file.path),
                MessageType::WARNING,
                &format!("spellbook: {text}"),
            );
        }
    }

    fn say_out_of_date(&self, plan: &Plan) {
        self.client.say_once(
            "regions-out-of-date",
            MessageType::INFO,
            &out_of_date_text(plan),
        );
    }

    /// Says each owned file left because its buffer has unsaved changes, once for each text the
    /// buffer holds.
    fn say_unsaved(&self, unsaved: &[PlannedFile]) {
        for file in unsaved {
            self.client.say_once(
                &format!(
                    "owned-unsaved {} {}",
                    file.path,
                    fnv64_hex(file.before.as_bytes())
                ),
                MessageType::WARNING,
                &unsaved_text(file),
            );
        }
    }

    fn say_line(&self, text: &str) {
        self.client.say(MessageType::INFO, text);
    }
}

/// Whether the project wants its regions synced on save (`[spellbook] sync_on_save`, on by
/// default).
fn sync_on_save_wanted(wired: &Wired) -> bool {
    spellbook_config(&wired.project).is_ok_and(|config| config.sync_on_save)
}

/// `spellbook: synced region modules in src/booking/commands/mod.rs (+1 −0)`; for an owned
/// file, `spellbook: wrote workout_rows.rs again (+12 −3)`, or, when it is the file just saved,
/// `spellbook: workout_rows.rs is spellbook's: written again. Change Workout (then run
/// persistence again) or the template instead.`
fn synced_text(file: &PlannedFile, saved: &Option<String>) -> String {
    let Some(owned) = &file.owned else {
        return format!(
            "spellbook: synced region {} in {} (+{} \u{2212}{})",
            region_of(file),
            file.path,
            file.added,
            file.removed
        );
    };
    let name = file_name(&file.path);
    match saved.as_deref() == Some(file.path.as_str()) {
        true => format!(
            "spellbook: {name} is spellbook's: written again. Change {} or the template instead.",
            owned.made_from
        ),
        false => format!(
            "spellbook: wrote {name} again (+{} \u{2212}{})",
            file.added, file.removed
        ),
    }
}

/// `spellbook: region modules in src/booking/commands/mod.rs was not synced (the editor
/// refused the edit); run spellbook sync`; for an owned file, `spellbook: workout_rows.rs was
/// not written again (…); run spellbook sync`.
fn not_synced_text(file: &PlannedFile, why: &str) -> String {
    match &file.owned {
        Some(_) => format!(
            "spellbook: {} was not written again ({why}); run spellbook sync",
            file_name(&file.path)
        ),
        None => format!(
            "spellbook: region {} in {} was not synced ({why}); run spellbook sync",
            region_of(file),
            file.path
        ),
    }
}

/// The plan without the owned files whose buffer holds unsaved changes (the text the plan read
/// is not the disk's), and those files: spellbook never writes over a person's unsaved typing.
fn without_unsaved_owned_files(wired: &Wired, plan: Plan) -> (Plan, Vec<PlannedFile>) {
    let has_unsaved_changes = |file: &PlannedFile| {
        file.owned.is_some()
            && file.status == FileStatus::Changed
            && wired
                .view
                .text(Path::new(&file.path))
                .is_ok_and(|on_disk| on_disk != file.before)
    };
    let (unsaved, kept): (Vec<PlannedFile>, Vec<PlannedFile>) =
        plan.files.iter().cloned().partition(has_unsaved_changes);
    (
        Plan {
            files: kept,
            ..plan
        },
        unsaved,
    )
}

/// `spellbook: workout_rows.rs has unsaved changes; spellbook did not write it again (save or
/// undo them, then save)`.
fn unsaved_text(file: &PlannedFile) -> String {
    format!(
        "spellbook: {} has unsaved changes; spellbook did not write it again (save or undo them, \
         then save)",
        file_name(&file.path)
    )
}

/// `spellbook: 1 region out of date; run spellbook sync`, `spellbook: 1 owned file out of
/// date; …`, or both joined by `and`.
fn out_of_date_text(plan: &Plan) -> String {
    let owned = plan
        .files
        .iter()
        .filter(|file| file.owned.is_some())
        .count();
    let regions = plan.files.len() - owned;
    let parts: Vec<String> = [
        (regions > 0).then(|| count_text(regions, "region", "regions")),
        (owned > 0).then(|| count_text(owned, "owned file", "owned files")),
    ]
    .into_iter()
    .flatten()
    .collect();
    format!(
        "spellbook: {} out of date; run spellbook sync",
        parts.join(" and ")
    )
}

fn count_text(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// The region (or regions, `a, b`) a file of a sync rewrites.
fn region_of(file: &PlannedFile) -> &str {
    file.region.as_deref().unwrap_or_default()
}
