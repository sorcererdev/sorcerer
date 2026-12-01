//! An installed pack updated: the pack's newer files taken, the person's changes kept, and what
//! could not be merged set aside for the person (see [`merge_pack`]).

use crate::domain::pack::{PACK_RECORD, PackAddress, PackRecord, PackStop, pack_name};
use crate::domain::pack_merge::{
    FileMerge, MergedFile, PACK_NEW_DIR, PackFiles, PendingCopy, merge_pack, pending_copies,
};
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
/// written, and each file it wrote, removed, or left for the person, by path (a copy an earlier
/// update set aside and the person has not merged yet among them, as `StillToMerge`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdatedPack {
    pub from: String,
    pub record: PackRecord,
    pub merged: Vec<MergedFile>,
}

/// The update's changes on disk, in the order they are made: what is removed, then what is
/// written. A folder the pack turned into a file is gone before the file is written.
struct Changes {
    removals: Vec<String>,
    writes: Vec<(String, Vec<u8>)>,
}

/// Updates the pack a project took: (1) reads `.sorcerer/pack.toml`, and stops when there is none
/// or it does not read; (2) fetches the pack at the recorded commit and at the address's
/// revision (the address given, else the recorded repository's default branch); (3) when that is
/// the recorded commit, stops there with nothing written; (4) compares each file's three
/// versions ([`merge_pack`]) and decides what becomes of each copy an earlier update set aside
/// under `.sorcerer/pack-new/` ([`pending_copies`]: a copy not merged yet is kept and named, and
/// one holding the person's merging stops the update when the pack changed its file again);
/// (5) stops, with nothing written, when a path it would write or remove is a link in the
/// project; (6) removes, then writes; (7) writes the new record last, so a failure part way
/// leaves the old revision recorded, says what was done, and the update can be run again.
///
/// Example: a project that took `web` at v1 and changed `shared.toml` updates to v2: v2's new
/// generator is added, its changed `rules.toml` replaces the untouched copy, `shared.toml` stays
/// the project's and v2's is written to `.sorcerer/pack-new/shared.toml`, and `pack.toml` records
/// v2's commit. An update to v3 that leaves `shared.toml` alone keeps that copy and names it.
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
    let was = files_of(&fetched.recorded);
    let merged = merge_pack(&was, &files_of(&fetched.now), &|path| {
        deps.project.read(path)
    });
    let pending = pending_fates(deps.project, &merged, &was)?;
    let changes = changes_of(&merged, &pending);
    no_link_in_the_way(deps.project, &changes)?;
    make(deps.project, &changes)?;
    let record = PackRecord {
        name: pack_name(fetched.now.manifest.as_deref(), &address.repo),
        repo: address.repo,
        rev: fetched.now.rev,
    };
    deps.project.write(PACK_RECORD, record.text().as_bytes())?;
    Ok(PackUpdate::Updated(UpdatedPack {
        from: recorded.rev,
        record,
        merged: with_still_to_merge(merged, &pending),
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

/// What becomes of each copy under `.sorcerer/pack-new/`; a copy holding the person's merging
/// of a file the pack changed again stops the update.
fn pending_fates(
    project: &dyn SorcererDir,
    merged: &[MergedFile],
    was: &PackFiles,
) -> Result<Vec<(String, PendingCopy)>, PackStop> {
    let fates = pending_copies(
        &project.files_in(PACK_NEW_DIR),
        merged,
        was,
        &|path| project.read(path),
        &|path| project.read(&set_aside_path(path)),
    );
    match fates
        .iter()
        .find(|(_, fate)| *fate == PendingCopy::MergeUnderWay)
    {
        Some((path, _)) => Err(PackStop::MergeUnderWay(path.clone())),
        None => Ok(fates),
    }
}

/// The removals (copies no longer needed, files gone from the pack) and the writes (the pack's
/// files taken, its copies set aside).
fn changes_of(merged: &[MergedFile], pending: &[(String, PendingCopy)]) -> Changes {
    let done_copies = pending
        .iter()
        .filter(|(_, fate)| *fate == PendingCopy::Done)
        .map(|(path, _)| set_aside_path(path));
    let gone = merged
        .iter()
        .filter(|file| file.merge == FileMerge::Removed)
        .map(|file| file.path.clone());
    let writes = merged.iter().filter_map(|file| match &file.merge {
        FileMerge::Added(bytes) | FileMerge::Updated(bytes) => {
            Some((file.path.clone(), bytes.clone()))
        }
        merge => merge
            .set_aside()
            .map(|bytes| (set_aside_path(&file.path), bytes.to_vec())),
    });
    Changes {
        removals: done_copies.chain(gone).collect(),
        writes: writes.collect(),
    }
}

/// Every path the update would write or remove is a plain file or folder in the project.
fn no_link_in_the_way(project: &dyn SorcererDir, changes: &Changes) -> Result<(), PackStop> {
    changes
        .removals
        .iter()
        .chain(changes.writes.iter().map(|(path, _)| path))
        .try_for_each(|path| project.no_link_at(path))
}

/// Removes, then writes; a stop part way says what was done before it.
fn make(project: &dyn SorcererDir, changes: &Changes) -> Result<(), PackStop> {
    let mut steps = changes
        .removals
        .iter()
        .map(|path| (path, project.remove(path)))
        .chain(
            changes
                .writes
                .iter()
                .map(|(path, bytes)| (path, project.write(path, bytes))),
        );
    steps
        .try_fold(Vec::new(), |done: Vec<String>, (path, made)| match made {
            Ok(()) => Ok(done
                .into_iter()
                .chain([format!(".sorcerer/{path}")])
                .collect()),
            Err(stop) => Err(PackStop::PartlyUpdated {
                why: crate::domain::pack::pack_stop_text(&stop),
                done,
            }),
        })
        .map(|_| ())
}

/// The merged files with each copy still waiting for the person named, in path order.
fn with_still_to_merge(
    merged: Vec<MergedFile>,
    pending: &[(String, PendingCopy)],
) -> Vec<MergedFile> {
    let still = pending
        .iter()
        .filter(|(_, fate)| *fate == PendingCopy::StillToMerge)
        .map(|(path, _)| MergedFile {
            path: path.clone(),
            merge: FileMerge::StillToMerge,
        });
    let mut all: Vec<MergedFile> = merged.into_iter().chain(still).collect();
    all.sort_by(|a, b| a.path.cmp(&b.path));
    all
}

/// Where the pack's copy of a file is set aside: `pack-new/<path>`.
fn set_aside_path(path: &str) -> String {
    format!("{PACK_NEW_DIR}/{path}")
}
