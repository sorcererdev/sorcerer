//! A plan applied: its changed files landed, its new files written, the generation recorded,
//! the open holes kept.

use std::collections::BTreeSet;
use std::path::Path;

use sorcerer_core::domain::token_fingerprint::TokenFingerprints;
use sorcerer_core::domain::unit::units_of;

use crate::domain::plan::{FileStatus, Plan, PlannedFile};
use crate::domain::record::{
    HolesOfTheGeneration, LinesMoved, RecordedUnit, UnitsOfText, UnitsWritten, WrittenEarlier,
    holes_after_generation, open_holes_of, record_of, units_written,
};
use crate::ports::clock::Clock;
use crate::ports::generation_store::GenerationStore;
use crate::ports::grammars::Grammars;
use crate::ports::holes_store::HolesStore;
use crate::ports::issued_timestamps::IssuedTimestamps;
use crate::ports::workspace::{Workspace, WriteRefused};

/// What applying writes to.
pub struct ApplyDeps<'a> {
    pub workspace: &'a dyn Workspace,
    pub generations: &'a dyn GenerationStore,
    pub holes: &'a dyn HolesStore,
    pub clock: &'a dyn Clock,
    /// What finds the units of the files written, for the record.
    pub grammars: &'a dyn Grammars,
    /// Where the plan's issued `timestamp` is kept as the project's last.
    pub timestamps: &'a dyn IssuedTimestamps,
}

/// What applying did: the files changed, written and skipped, and the file refused, if one was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedGeneration {
    pub plan: Plan,
    pub changed: Vec<String>,
    /// The changed files this apply wrote to disk itself; the others in `changed` the editor
    /// landed, and they are its buffers to save.
    pub saved_to_disk: Vec<String>,
    pub written: Vec<String>,
    pub skipped: Vec<String>,
    /// The file that stopped the writing, and why; the files after it were not written.
    pub refused: Option<(String, WriteRefused)>,
}

/// Who lands a plan's changed files: this use case, through the workspace (the command line),
/// or the editor, which applied them as one undoable edit before asking for the rest (the
/// server), or the editor for some of them, the files it has open, and this use case for the
/// others (a generation applied from the editor).
///
/// Example: a generation that changes `main.py` (open) and `routes.py` (not open) is applied with
/// `ByTheEditorOnly(["main.py"])`: `routes.py` is written to disk here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangesLanded {
    NotYet,
    ByTheEditor,
    ByTheEditorOnly(BTreeSet<String>),
}

impl ChangesLanded {
    /// Whether the editor landed the changed file at this path.
    fn by_the_editor(&self, path: &str) -> bool {
        match self {
            ChangesLanded::NotYet => false,
            ChangesLanded::ByTheEditor => true,
            ChangesLanded::ByTheEditorOnly(paths) => paths.contains(path),
        }
    }
}

/// Applies a plan: (1) writes its changed files the editor did not land, each only if the disk
/// still has the text the plan saw; all of them, and every aggregate record the plan writes,
/// are checked before the first is written, so one refusal writes nothing at all; (2) writes its
/// new files in order, stopping at the first refusal (the files already written stay: each is a
/// whole new file the person can delete); (3) writes the aggregate records last, and only when
/// nothing was refused, so a record never names files that were not written; (4) appends the
/// generation's record, with the units it wrote whole in each file (see `units_written_in`);
/// (5) keeps the `timestamp` spellbook issued the plan as the project's last, so the next
/// plan's is later; (6) adds the placeholder places in the changed and written files to the
/// open holes.
///
/// Example: if `cancel_table.py` appeared between the plan and now, it is refused, the test
/// file after it is not written, the aggregate's record is left as it was, and the generation
/// names only what was; if `close_table.py` was edited after a fix was planned, nothing is
/// written at all.
pub fn apply_plan(
    deps: &ApplyDeps,
    plan: Plan,
    landed: ChangesLanded,
) -> sorcerer_core::Result<AppliedGeneration> {
    let ChangedFiles {
        all: changed,
        saved_to_disk,
    } = match land_changed_files(deps.workspace, &plan, &landed) {
        Ok(landed) => landed,
        Err(refused) => {
            return Ok(AppliedGeneration {
                plan,
                changed: Vec::new(),
                saved_to_disk: Vec::new(),
                written: Vec::new(),
                skipped: Vec::new(),
                refused: Some(refused),
            });
        }
    };
    let (new_written, refused) = write_new_files(deps.workspace, &plan);
    let records = match refused {
        None => write_records(deps.workspace, &plan, &landed),
        Some(_) => RecordsWritten::default(),
    };
    let refused = refused.or(records.refused);
    let written: Vec<String> = [new_written, records.new].concat();
    let changed: Vec<String> = [changed, records.changed.clone()].concat();
    let saved_to_disk: Vec<String> = [saved_to_disk, records.saved_to_disk].concat();
    let skipped: Vec<String> = plan
        .files
        .iter()
        .filter(|file| file.status == FileStatus::Skipped)
        .map(|file| file.path.clone())
        .collect();
    let kept: Vec<String> = written
        .iter()
        .chain(&skipped)
        .chain(&changed)
        .cloned()
        .collect();
    let units = units_written_in(deps, &plan, &kept);
    deps.generations
        .append(&record_of(&plan, deps.clock.now(), &kept, &units))?;
    if let Some(issued) = plan.issued_timestamp {
        deps.timestamps.keep(issued)?;
    }
    let generation = holes_of_the_generation(&plan, &written, &changed);
    deps.holes
        .change(&mut |saved| holes_after_generation(saved, &generation))?;
    Ok(AppliedGeneration {
        plan,
        changed,
        saved_to_disk,
        written,
        skipped,
        refused,
    })
}

/// What the saved holes follow after the generation: the files written whole, how the lines of
/// the files changed moved, and the hole places in the files written or changed.
fn holes_of_the_generation(
    plan: &Plan,
    written: &[String],
    changed: &[String],
) -> HolesOfTheGeneration {
    let with_holes: Vec<String> = changed.iter().chain(written).cloned().collect();
    let changed_files: Vec<&PlannedFile> = plan
        .files
        .iter()
        .filter(|file| changed.contains(&file.path))
        .collect();
    HolesOfTheGeneration {
        written: written.to_vec(),
        lines_moved: LinesMoved::of(&changed_files),
        placed: open_holes_of(plan, &with_holes),
    }
}

/// The units the generation wrote whole in each kept file it wrote or changed, by path (see
/// `units_written`, which also counts a unit an earlier generation wrote and this one grew). An
/// aggregate's record holds none: it is spellbook's own file, not code to review. A
/// fix records none: its text can carry the code its finding was about. A file whose grammar
/// cannot be had, or that does not parse, records none, and records that do not read name no
/// earlier units. Recording too few only means scry reviews more.
fn units_written_in(deps: &ApplyDeps, plan: &Plan, kept: &[String]) -> UnitsWritten {
    if plan.fix.is_some() {
        return UnitsWritten::new();
    }
    let earlier = WrittenEarlier::of(&deps.generations.all().unwrap_or_default());
    plan.files
        .iter()
        .filter(|file| matches!(file.status, FileStatus::New | FileStatus::Changed))
        .filter(|file| !file.is_spellbooks_own())
        .filter(|file| kept.contains(&file.path))
        .map(|file| {
            (
                file.path.clone(),
                units_written_to(deps.grammars, file, &earlier),
            )
        })
        .filter(|(_, units)| !units.is_empty())
        .collect()
}

/// The units one file's text as planned holds that the generation wrote whole.
fn units_written_to(
    grammars: &dyn Grammars,
    file: &PlannedFile,
    earlier: &WrittenEarlier,
) -> Vec<RecordedUnit> {
    let Ok(Some(language)) = grammars.for_path(Path::new(&file.path)) else {
        return Vec::new();
    };
    let units_in = |text: &str| {
        let units = units_of(&language, text).unwrap_or_default();
        UnitsOfText {
            tokens: TokenFingerprints::of_units(&language, text, &units).unwrap_or_default(),
            units,
        }
    };
    units_written(
        file,
        &units_in(&file.text),
        &units_in(&file.before),
        earlier,
    )
}

/// The plan's changed files, every one and those this apply wrote to disk itself (the others
/// the editor landed).
struct ChangedFiles {
    all: Vec<String>,
    saved_to_disk: Vec<String>,
}

/// The plan's changed files, each written to disk unless the editor landed it. Every one to
/// write is checked before the first is written, so a refusal leaves them all as they were.
fn land_changed_files(
    workspace: &dyn Workspace,
    plan: &Plan,
    landed: &ChangesLanded,
) -> Result<ChangedFiles, (String, WriteRefused)> {
    if let Some(refused) = first_changed_file_refused(workspace, plan, landed) {
        return Err(refused);
    }
    let to_disk = changed_files_to_disk(plan, landed);
    for file in &to_disk {
        workspace
            .write_changed(Path::new(&file.path), &file.before, &file.text)
            .map_err(|refused| (file.path.clone(), refused))?;
    }
    Ok(ChangedFiles {
        all: plan
            .changed_files()
            .iter()
            .filter(|file| !file.is_spellbooks_own() || landed.by_the_editor(&file.path))
            .map(|file| file.path.clone())
            .collect(),
        saved_to_disk: to_disk.iter().map(|file| file.path.clone()).collect(),
    })
}

/// The first of the plan's changed files this apply would write to disk, and of the new
/// aggregate records it writes, that cannot be written now, with why: most often a file edited on
/// disk after the plan, or a record the fences refuse. `None` when every one can be written.
/// Nothing is written.
///
/// Example: a crud plan changes `app.rs` (the editor lands it) and six `mod.rs` files; a
/// formatter rewrote the third `mod.rs` since the plan, so this returns that file and
/// `WriteRefused::Changed`, and the editor is never asked to land `app.rs`.
pub fn first_changed_file_refused(
    workspace: &dyn Workspace,
    plan: &Plan,
    landed: &ChangesLanded,
) -> Option<(String, WriteRefused)> {
    let changed = changed_files_to_disk(plan, landed).into_iter().chain(
        records_to_disk(plan, landed)
            .into_iter()
            .filter(|file| file.status == FileStatus::Changed),
    );
    let new_records = records_to_disk(plan, landed)
        .into_iter()
        .filter(|file| file.status == FileStatus::New);
    changed
        .map(|file| {
            (
                file,
                workspace.still_holds(Path::new(&file.path), &file.before),
            )
        })
        .chain(new_records.map(|file| (file, workspace.could_write_new(Path::new(&file.path)))))
        .find_map(|(file, can)| can.err().map(|refused| (file.path.clone(), refused)))
}

/// The plan's changed files the editor did not land, but the aggregate records, in the plan's
/// order.
fn changed_files_to_disk<'p>(plan: &'p Plan, landed: &ChangesLanded) -> Vec<&'p PlannedFile> {
    plan.changed_files()
        .into_iter()
        .filter(|file| !file.is_spellbooks_own() && !landed.by_the_editor(&file.path))
        .collect()
}

/// The aggregate records this apply writes itself, new or changed (the editor lands none it
/// did not say), in the plan's order.
fn records_to_disk<'p>(plan: &'p Plan, landed: &ChangesLanded) -> Vec<&'p PlannedFile> {
    plan.files
        .iter()
        .filter(|file| file.is_spellbooks_own())
        .filter(|file| matches!(file.status, FileStatus::New | FileStatus::Changed))
        .filter(|file| !landed.by_the_editor(&file.path))
        .collect()
}

/// The aggregate records written last: the new ones, the changed ones (all of them saved to
/// disk here), and the one refused, if one was.
#[derive(Default)]
struct RecordsWritten {
    new: Vec<String>,
    changed: Vec<String>,
    saved_to_disk: Vec<String>,
    refused: Option<(String, WriteRefused)>,
}

/// Writes the plan's aggregate records, once every other file is in place, until one is
/// refused.
fn write_records(workspace: &dyn Workspace, plan: &Plan, landed: &ChangesLanded) -> RecordsWritten {
    records_to_disk(plan, landed)
        .into_iter()
        .fold(RecordsWritten::default(), |done, file| {
            if done.refused.is_some() {
                return done;
            }
            let path = Path::new(&file.path);
            let wrote = match file.status {
                FileStatus::New => workspace.write_new(path, file.bytes()),
                _ => workspace.write_changed(path, &file.before, &file.text),
            };
            match (wrote, file.status) {
                (Err(refused), _) => RecordsWritten {
                    refused: Some((file.path.clone(), refused)),
                    ..done
                },
                (Ok(()), FileStatus::New) => RecordsWritten {
                    new: [done.new, vec![file.path.clone()]].concat(),
                    ..done
                },
                (Ok(()), _) => RecordsWritten {
                    changed: [done.changed, vec![file.path.clone()]].concat(),
                    saved_to_disk: [done.saved_to_disk, vec![file.path.clone()]].concat(),
                    ..done
                },
            }
        })
}

/// Writes the plan's new files but the aggregate records, in order, until one is refused.
fn write_new_files(
    workspace: &dyn Workspace,
    plan: &Plan,
) -> (Vec<String>, Option<(String, WriteRefused)>) {
    let mut written = Vec::new();
    for file in plan
        .new_files()
        .into_iter()
        .filter(|file| !file.is_spellbooks_own())
    {
        if let Err(refused) = workspace.write_new(Path::new(&file.path), file.bytes()) {
            return (written, Some((file.path.clone(), refused)));
        }
        written.push(file.path.clone());
    }
    (written, None)
}
