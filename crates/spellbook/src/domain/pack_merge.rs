//! Updating an installed pack, file by file: each file of the pack at the revision the project
//! took, the same file in the pack now, and the project's copy are compared, and that decides
//! what the update does with it. Nothing is merged inside a file: a file changed on both sides
//! keeps the project's copy, and the pack's new one is set beside it under `.sorcerer/pack-new/`.

use std::collections::{BTreeMap, BTreeSet};

use crate::domain::aggregate_record::RECORDS_DIR;
use crate::domain::pack::{PACK_RECORD, SPELLBOOK_DIR};

/// Where an update puts the pack's version of each file it could not take, relative to
/// `.sorcerer/`, at the file's own path below it. A copy stays there until the person has taken
/// it (the project's file reads the same), or a newer update replaces it with the pack's newer
/// copy (see [`pending_copies`]).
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
    /// An earlier update's copy under [`PACK_NEW_DIR`] that the person has not merged yet:
    /// kept, and named again.
    StillToMerge,
}

impl FileMerge {
    /// Whether the person has something to look at: a copy kept that the pack changed or dropped.
    pub fn needs_the_person(&self) -> bool {
        matches!(
            self,
            FileMerge::ChangedOnBothSides(_)
                | FileMerge::RemovedHereChangedThere(_)
                | FileMerge::ChangedHereGoneThere
                | FileMerge::StillToMerge
        )
    }

    /// The pack's copy this merge sets aside under [`PACK_NEW_DIR`], when it sets one.
    pub fn set_aside(&self) -> Option<&[u8]> {
        match self {
            FileMerge::ChangedOnBothSides(bytes) | FileMerge::RemovedHereChangedThere(bytes) => {
                Some(bytes)
            }
            _ => None,
        }
    }
}

/// What an update does with a copy an earlier update left under [`PACK_NEW_DIR`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingCopy {
    /// The person took it (the project's file reads the same), or this update settles the file
    /// another way (updated, added or removed): the copy is removed.
    Done,
    /// This update sets the pack's newer copy aside in its place; the copy was the pack's own,
    /// untouched.
    Replaced,
    /// The person has not merged it, and this update says nothing new of the file: kept.
    StillToMerge,
    /// The person edited the copy (a merge under way) and the pack changed the file again: the
    /// update stops, so neither is lost.
    MergeUnderWay,
}

/// What happens to each copy under [`PACK_NEW_DIR`] (`pending`: each one's path below it),
/// given this update's merge. `here` reads the project's file, `copy` the pending copy, and
/// `recorded` is the pack at the revision the copy came from.
///
/// Example: `spellbook/shared.toml` left by the update to v2, the person's file still their
/// own, and v3 leaves the file alone: `StillToMerge`. Had they copied it over their file:
/// `Done`.
pub fn pending_copies(
    pending: &[String],
    merged: &[MergedFile],
    recorded: &PackFiles,
    here: &dyn Fn(&str) -> Option<Vec<u8>>,
    copy: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Vec<(String, PendingCopy)> {
    pending
        .iter()
        .map(|path| {
            let now = merged.iter().find(|file| &file.path == path);
            let copied = copy(path);
            let taken = same_text(here(path).as_deref(), copied.as_deref());
            let untouched = same_text(copied.as_deref(), recorded.get(path).map(Vec::as_slice));
            let fate = match now.map(|file| &file.merge) {
                _ if taken => PendingCopy::Done,
                Some(merge) if merge.set_aside().is_some() && untouched => PendingCopy::Replaced,
                Some(merge) if merge.set_aside().is_some() => PendingCopy::MergeUnderWay,
                Some(FileMerge::Added(_) | FileMerge::Updated(_) | FileMerge::Removed) => {
                    PendingCopy::Done
                }
                _ => PendingCopy::StillToMerge,
            };
            (path.clone(), fate)
        })
        .collect()
}

/// Every file an update touches or names, by path: the files of the pack at the recorded revision
/// and now, each compared with the project's copy (`here` reads it; `None` is no file). Files
/// the project owns are never part of it: `pack.toml`, `state/` and the spellbook's `records/`.
///
/// Example: the recorded pack has `rules.toml` as `# v1` and the pack now has `# v2`. A project
/// whose `rules.toml` still reads `# v1` gets `Updated(# v2)`; one that reads `# mine` gets
/// `ChangedOnBothSides(# v2)`; one that reads `# v2` already gets nothing.
///
/// A file the pack renamed by case alone (`Rules.toml` to `rules.toml`) is one file to a disk
/// that does not tell case apart, so it is merged as a rename: the old name removed and the new
/// added when the project's copy is untouched, else the project's kept and the pack's set aside.
/// Line endings do not count when comparing: a checkout that turned `\n` into `\r\n` has not
/// changed a file.
pub fn merge_pack(
    recorded: &PackFiles,
    now: &PackFiles,
    here: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Vec<MergedFile> {
    let renames = case_renames(recorded, now);
    let renamed = |path: &str| {
        renames
            .iter()
            .any(|(old, new)| path == *old || path == *new)
    };
    let paths: BTreeSet<&String> = recorded.keys().chain(now.keys()).collect();
    let plain = paths
        .into_iter()
        .filter(|path| !is_the_projects_own(path) && !renamed(path))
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
        });
    let mut merged: Vec<MergedFile> = plain
        .chain(
            renames
                .iter()
                .flat_map(|(old, new)| merge_rename(old, new, recorded, now, here)),
        )
        .collect();
    merged.sort_by(|a, b| a.path.cmp(&b.path));
    merged
}

/// Whether a path under `.sorcerer/` is the project's alone, which no pack writes: the pack
/// record, what tools remember (`state/`), the aggregates' records and the copies an update set
/// aside.
fn is_the_projects_own(path: &str) -> bool {
    let records = format!("{SPELLBOOK_DIR}/{RECORDS_DIR}/");
    let set_aside = format!("{PACK_NEW_DIR}/");
    path == PACK_RECORD
        || path.starts_with("state/")
        || path.starts_with(&records)
        || path.starts_with(&set_aside)
}

/// The files the pack renamed by case alone: each `(old, new)` with the old only in the
/// recorded pack and the new only in the pack now.
fn case_renames<'p>(recorded: &'p PackFiles, now: &'p PackFiles) -> Vec<(&'p str, &'p str)> {
    recorded
        .keys()
        .filter(|old| !now.contains_key(*old) && !is_the_projects_own(old))
        .filter_map(|old| {
            now.keys()
                .find(|new| {
                    !recorded.contains_key(*new) && new.to_lowercase() == old.to_lowercase()
                })
                .map(|new| (old.as_str(), new.as_str()))
        })
        .collect()
}

/// A rename by case alone: the old name removed and the new added when the project's copy is the
/// recorded one; otherwise the merge of the new name against the old name's recorded copy.
fn merge_rename(
    old: &str,
    new: &str,
    recorded: &PackFiles,
    now: &PackFiles,
    here: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Vec<MergedFile> {
    let was = recorded.get(old).map(Vec::as_slice);
    let becomes = now.get(new).cloned().unwrap_or_default();
    let ours = here(old);
    match same_text(ours.as_deref(), was) {
        true => vec![
            MergedFile {
                path: old.to_string(),
                merge: FileMerge::Removed,
            },
            MergedFile {
                path: new.to_string(),
                merge: FileMerge::Added(becomes),
            },
        ],
        false => merge_one(was, Some(&becomes), here(new).as_deref())
            .map(|merge| MergedFile {
                path: new.to_string(),
                merge,
            })
            .into_iter()
            .collect(),
    }
}

/// One file's merge from its three versions, `None` when there is nothing to do or say: the
/// project has the pack's version already, or only the project changed it.
fn merge_one(
    recorded: Option<&[u8]>,
    now: Option<&[u8]>,
    here: Option<&[u8]>,
) -> Option<FileMerge> {
    let untouched_here = same_text(here, recorded);
    let unchanged_in_the_pack = same_text(now, recorded);
    match (now, here) {
        _ if same_text(now, here) || unchanged_in_the_pack => None,
        (Some(new), None) if untouched_here => Some(FileMerge::Added(new.to_vec())),
        (Some(new), Some(ours)) if untouched_here => {
            Some(FileMerge::Updated(in_the_line_endings_of(new, ours)))
        }
        (None, _) if untouched_here => Some(FileMerge::Removed),
        (Some(new), Some(_)) => Some(FileMerge::ChangedOnBothSides(new.to_vec())),
        (Some(new), None) => Some(FileMerge::RemovedHereChangedThere(new.to_vec())),
        (None, _) => Some(FileMerge::ChangedHereGoneThere),
    }
}

/// Whether two versions of a file are the same, line endings aside (`\r\n` reads as `\n`).
fn same_text(a: Option<&[u8]>, b: Option<&[u8]>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a == b || without_carriage_returns(a) == without_carriage_returns(b),
        (None, None) => true,
        _ => false,
    }
}

fn without_carriage_returns(bytes: &[u8]) -> Vec<u8> {
    bytes
        .iter()
        .enumerate()
        .filter(|(at, byte)| !(**byte == b'\r' && bytes.get(at + 1) == Some(&b'\n')))
        .map(|(_, byte)| *byte)
        .collect()
}

/// The pack's new text in the project's line endings: `\r\n` when the project's copy has them
/// and the pack's has none. A file that is not text is left as it is.
fn in_the_line_endings_of(new: &[u8], ours: &[u8]) -> Vec<u8> {
    let crlf = |bytes: &[u8]| bytes.windows(2).any(|pair| pair == b"\r\n");
    let is_text = std::str::from_utf8(new).is_ok() && !new.contains(&0);
    match is_text && crlf(ours) && !crlf(new) {
        true => new
            .iter()
            .flat_map(|byte| match byte {
                b'\n' => vec![b'\r', b'\n'],
                other => vec![*other],
            })
            .collect(),
        false => new.to_vec(),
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

        let theirs: PackFiles = [("pack-new/x.toml".to_string(), bytes("new"))].into();
        assert!(merge_pack(&recorded, &theirs, &|_| None).is_empty());
    }

    #[test]
    fn a_rename_of_case_alone_removes_the_old_name_first_and_adds_the_new() {
        let recorded: PackFiles = [("spellbook/Rules.toml".to_string(), bytes("1"))].into();
        let now: PackFiles = [("spellbook/rules.toml".to_string(), bytes("2"))].into();
        // a disk that does not tell case apart reads either name as the one file
        let here = |path: &str| (path.to_lowercase() == "spellbook/rules.toml").then(|| bytes("1"));
        let merged = merge_pack(&recorded, &now, &here);
        assert_eq!(
            merged,
            vec![
                MergedFile {
                    path: "spellbook/Rules.toml".into(),
                    merge: FileMerge::Removed
                },
                MergedFile {
                    path: "spellbook/rules.toml".into(),
                    merge: FileMerge::Added(bytes("2"))
                },
            ]
        );
        // edited here: kept, and the pack's copy set aside
        let edited =
            |path: &str| (path.to_lowercase() == "spellbook/rules.toml").then(|| bytes("mine"));
        let merged = merge_pack(&recorded, &now, &edited);
        assert_eq!(
            merged,
            vec![MergedFile {
                path: "spellbook/rules.toml".into(),
                merge: FileMerge::ChangedOnBothSides(bytes("2"))
            }]
        );
    }
}
