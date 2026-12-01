//! An installed pack updated: the pack's newer files taken, the person's changes kept, and what
//! could not be merged set aside for the person (see [`merge_pack`]).

use crate::domain::pack::{PACK_RECORD, PackAddress, PackRecord, PackStop, pack_name};
use crate::domain::pack_merge::{FileMerge, MergedFile, PACK_NEW_DIR, PackFiles, merge_pack};
use crate::ports::pack_source::{FetchedPack, SorcererDir};
use crate::usecases::install_pack::InstallDeps;

/// What updating did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackUpdate {
    /// The pack is at the recorded commit still: nothing was written.
    AlreadyAt(PackRecord),
    Updated(UpdatedPack),
}

/// An update that moved the project to a newer revision: the commit it came from, the record
/// written, and each file it wrote, removed, or left for the person, by path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdatedPack {
    pub from: String,
    pub record: PackRecord,
    pub merged: Vec<MergedFile>,
}

/// Updates the pack a project took: (1) reads `.sorcerer/pack.toml`, and stops when there is none
/// or it does not read; (2) fetches the pack at the recorded commit and at the address's
/// revision (the address given, else the recorded repository's default branch); (3) when that is
/// the recorded commit, stops there with nothing written; (4) compares each file's three
/// versions ([`merge_pack`]); (5) empties `.sorcerer/pack-new/`; (6) writes, removes, or sets
/// aside each file; (7) writes the new record last, so a failure part way leaves the old
/// revision recorded and the update can be run again.
///
/// Example: a project that took `web` at v1 and changed `shared.toml` updates to v2: v2's new
/// generator is added, its changed `rules.toml` replaces the untouched copy, `shared.toml` stays
/// the project's and v2's is written to `.sorcerer/pack-new/shared.toml`, and `pack.toml` records
/// v2's commit.
pub fn update_pack(
    deps: &InstallDeps,
    address: Option<&PackAddress>,
) -> Result<PackUpdate, PackStop> {
    let recorded = recorded_pack(deps.project)?;
    let address = address.cloned().unwrap_or_else(|| PackAddress {
        repo: recorded.repo.clone(),
        rev: None,
    });
    let fetched = deps.source.fetch_since(&address, &recorded.rev)?;
    if fetched.now.rev == recorded.rev {
        return Ok(PackUpdate::AlreadyAt(recorded));
    }
    let merged = merge_pack(
        &files_of(&fetched.recorded),
        &files_of(&fetched.now),
        &|path| deps.project.read(path),
    );
    deps.project.remove(PACK_NEW_DIR)?;
    for file in &merged {
        apply(deps.project, file)?;
    }
    let record = PackRecord {
        name: pack_name(fetched.now.manifest.as_deref(), &address.repo),
        repo: address.repo,
        rev: fetched.now.rev,
    };
    deps.project.write(PACK_RECORD, record.text().as_bytes())?;
    Ok(PackUpdate::Updated(UpdatedPack {
        from: recorded.rev,
        record,
        merged,
    }))
}

fn recorded_pack(project: &dyn SorcererDir) -> Result<PackRecord, PackStop> {
    let bytes = project.read(PACK_RECORD).ok_or(PackStop::NoRecord)?;
    PackRecord::read(&String::from_utf8_lossy(&bytes))
}

fn files_of(pack: &FetchedPack) -> PackFiles {
    pack.files
        .iter()
        .map(|file| (file.path.clone(), file.bytes.clone()))
        .collect()
}

/// Does what one file's merge says on disk; a file kept for the person changes nothing there.
fn apply(project: &dyn SorcererDir, file: &MergedFile) -> Result<(), PackStop> {
    match &file.merge {
        FileMerge::Added(bytes) | FileMerge::Updated(bytes) => project.write(&file.path, bytes),
        FileMerge::Removed => project.remove(&file.path),
        FileMerge::ChangedOnBothSides(bytes) | FileMerge::RemovedHereChangedThere(bytes) => {
            project.write(&format!("{PACK_NEW_DIR}/{}", file.path), bytes)
        }
        FileMerge::ChangedHereGoneThere => Ok(()),
    }
}
