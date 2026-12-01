//! Updating an installed pack, file by file: each file of the pack at the revision the project
//! took, the same file in the pack now, and the project's copy are compared, and that decides
//! what the update does with it. Nothing is merged inside a file: a file changed on both sides
//! keeps the project's copy, and the pack's new one is set beside it under `.sorcerer/pack-new/`.

use std::collections::BTreeMap;

use crate::domain::aggregate_record::RECORDS_DIR;
use crate::domain::pack::{PACK_RECORD, SPELLBOOK_DIR};

/// Where an update puts the pack's version of each file it could not take, relative to
/// `.sorcerer/`, at the file's own path below it. Each update that moves to a new revision
/// starts it afresh.
///
/// Example: the pack's new `spellbook/rules.toml` goes to `.sorcerer/pack-new/spellbook/rules.toml`.
pub const PACK_NEW_DIR: &str = "pack-new";

/// A pack's `.sorcerer/` at one revision: each file's path there, with `/`, and its bytes.
pub type PackFiles = BTreeMap<String, Vec<u8>>;

/// One file an update does something with, or has something to say about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedFile {
    /// Its path under `.sorcerer/`, with `/`.
    pub path: String,
    pub merge: FileMerge,
}

/// What an update does with one file. A variant that holds bytes holds the pack's new version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileMerge {
    /// New in the pack, and the project has no copy: written.
    Added(Vec<u8>),
    /// Changed in the pack, untouched here: written over the project's copy.
    Updated(Vec<u8>),
    /// Gone from the pack, untouched here: removed.
    Removed,
    /// Changed here and in the pack (or added on both sides): the project's copy kept, the pack's
    /// written under [`PACK_NEW_DIR`].
    ChangedOnBothSides(Vec<u8>),
    /// Removed here, changed in the pack: left removed, the pack's written under
    /// [`PACK_NEW_DIR`].
    RemovedHereChangedThere(Vec<u8>),
    /// Changed here, gone from the pack: the project's copy kept.
    ChangedHereGoneThere,
}

impl FileMerge {
    /// Whether the person has something to look at: a copy kept that the pack changed or dropped.
    pub fn needs_the_person(&self) -> bool {
        matches!(
            self,
            FileMerge::ChangedOnBothSides(_)
                | FileMerge::RemovedHereChangedThere(_)
                | FileMerge::ChangedHereGoneThere
        )
    }
}

/// Every file an update touches or names, by path: the files of the pack at the recorded revision
/// and now, each compared with the project's copy (`here` reads it; `None` is no file). Files
/// the project owns are never part of it: `pack.toml`, `state/` and the spellbook's `records/`.
///
/// Example: the recorded pack has `rules.toml` as `# v1` and the pack now has `# v2`. A project
/// whose `rules.toml` still reads `# v1` gets `Updated(# v2)`; one that reads `# mine` gets
/// `ChangedOnBothSides(# v2)`; one that reads `# v2` already gets nothing.
pub fn merge_pack(
    recorded: &PackFiles,
    now: &PackFiles,
    here: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Vec<MergedFile> {
    let paths: std::collections::BTreeSet<&String> = recorded.keys().chain(now.keys()).collect();
    paths
        .into_iter()
        .filter(|path| !is_the_projects_own(path))
        .filter_map(|path| {
            let merge = merge_one(
                recorded.get(path).map(Vec::as_slice),
                now.get(path).map(Vec::as_slice),
                here(path).as_deref(),
            )?;
            Some(MergedFile {
                path: path.clone(),
                merge,
            })
        })
        .collect()
}

/// Whether a path under `.sorcerer/` is the project's alone, which no pack writes: the pack
/// record, what tools remember (`state/`) and the aggregates' records.
fn is_the_projects_own(path: &str) -> bool {
    let records = format!("{SPELLBOOK_DIR}/{RECORDS_DIR}/");
    path == PACK_RECORD || path.starts_with("state/") || path.starts_with(&records)
}

/// One file's merge from its three versions, `None` when there is nothing to do or say: the
/// project has the pack's version already, or only the project changed it.
fn merge_one(
    recorded: Option<&[u8]>,
    now: Option<&[u8]>,
    here: Option<&[u8]>,
) -> Option<FileMerge> {
    let untouched_here = here == recorded;
    let unchanged_in_the_pack = now == recorded;
    match (now, here) {
        _ if now == here || unchanged_in_the_pack => None,
        (Some(new), None) if untouched_here => Some(FileMerge::Added(new.to_vec())),
        (Some(new), Some(_)) if untouched_here => Some(FileMerge::Updated(new.to_vec())),
        (None, _) if untouched_here => Some(FileMerge::Removed),
        (Some(new), Some(_)) => Some(FileMerge::ChangedOnBothSides(new.to_vec())),
        (Some(new), None) => Some(FileMerge::RemovedHereChangedThere(new.to_vec())),
        (None, _) => Some(FileMerge::ChangedHereGoneThere),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merge(recorded: Option<&str>, now: Option<&str>, here: Option<&str>) -> Option<FileMerge> {
        merge_one(
            recorded.map(str::as_bytes),
            now.map(str::as_bytes),
            here.map(str::as_bytes),
        )
    }

    fn bytes(text: &str) -> Vec<u8> {
        text.as_bytes().to_vec()
    }

    #[test]
    fn untouched_files_take_the_packs_change() {
        assert_eq!(
            merge(Some("1"), Some("2"), Some("1")),
            Some(FileMerge::Updated(bytes("2")))
        );
        assert_eq!(
            merge(None, Some("2"), None),
            Some(FileMerge::Added(bytes("2")))
        );
        assert_eq!(merge(Some("1"), None, Some("1")), Some(FileMerge::Removed));
    }

    #[test]
    fn a_file_the_pack_did_not_change_or_that_matches_it_is_left_alone() {
        assert_eq!(merge(Some("1"), Some("1"), Some("mine")), None);
        assert_eq!(merge(Some("1"), Some("1"), None), None);
        assert_eq!(merge(Some("1"), Some("2"), Some("2")), None);
        assert_eq!(merge(Some("1"), None, None), None);
    }

    #[test]
    fn a_file_changed_on_both_sides_keeps_the_projects_copy() {
        assert_eq!(
            merge(Some("1"), Some("2"), Some("mine")),
            Some(FileMerge::ChangedOnBothSides(bytes("2")))
        );
        assert_eq!(
            merge(None, Some("2"), Some("mine")),
            Some(FileMerge::ChangedOnBothSides(bytes("2")))
        );
        assert_eq!(
            merge(Some("1"), Some("2"), None),
            Some(FileMerge::RemovedHereChangedThere(bytes("2")))
        );
        assert_eq!(
            merge(Some("1"), None, Some("mine")),
            Some(FileMerge::ChangedHereGoneThere)
        );
    }

    #[test]
    fn the_projects_own_files_are_never_merged() {
        let recorded = PackFiles::new();
        let now: PackFiles = [
            "pack.toml",
            "state/x.json",
            "spellbook/records/a.b.toml",
            "spellbook/rules.toml",
        ]
        .into_iter()
        .map(|path| (path.to_string(), bytes("new")))
        .collect();
        let merged = merge_pack(&recorded, &now, &|_| None);
        let paths: Vec<&str> = merged.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, ["spellbook/rules.toml"]);
    }
}
