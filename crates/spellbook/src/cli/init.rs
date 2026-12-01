//! `spellbook init --pack <repo>[@rev]`: copies a pack's `.sorcerer/` into the project and records
//! where it came from. `spellbook init --update [--pack <repo>[@rev]]` takes a newer revision of
//! the pack recorded.

use std::io::Write;
use std::path::Path;

use anyhow::Result;

use crate::adapters::disk_sorcerer_dir::DiskSorcererDir;
use crate::adapters::git_pack_source::GitPackSource;
use crate::domain::pack::{PACK_RECORD, PackAddress, pack_stop_text};
use crate::domain::pack_merge::{FileMerge, MergedFile, PACK_NEW_DIR};
use crate::usecases::install_pack::{InstallDeps, InstalledPack, install_pack};
use crate::usecases::update_pack::{PackUpdate, UpdatedPack, update_pack};

/// Installs the pack into the project at `root` and prints what was copied and kept. A stop (a
/// spellbook there already, a fetch that failed) prints its sentence and exits 2.
pub(super) fn init(
    root: &Path,
    pack: &str,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32> {
    let address = match PackAddress::parse(pack) {
        Ok(address) => address,
        Err(why) => {
            writeln!(err, "spellbook: {why}")?;
            return Ok(2);
        }
    };
    let project = DiskSorcererDir {
        root: root.to_path_buf(),
    };
    let deps = InstallDeps {
        source: &GitPackSource,
        project: &project,
    };
    match install_pack(&deps, &address) {
        Ok(installed) => {
            write!(out, "{}", installed_text(&installed))?;
            Ok(0)
        }
        Err(stop) => {
            writeln!(err, "spellbook: {}", pack_stop_text(&stop))?;
            Ok(2)
        }
    }
}

/// What was installed, in a few lines.
///
/// Example:
/// ```text
/// pack rust-web at 1a2b3c4d5e6f: 24 files copied into .sorcerer/
///   = .sorcerer/config.toml  (the project's own, kept)
///   + .sorcerer/pack.toml  (where the pack came from)
/// next: spellbook list
/// ```
fn installed_text(installed: &InstalledPack) -> String {
    let record = &installed.record;
    let mut text = format!(
        "pack {} at {}: {} copied into .sorcerer/\n",
        record.name,
        short(&record.rev),
        super::format::count(installed.copied.len(), "file", "files")
    );
    for kept in &installed.kept {
        text.push_str(&format!(
            "  = .sorcerer/{kept}  (the project's own, kept)\n"
        ));
    }
    text.push_str(&format!(
        "  + .sorcerer/{PACK_RECORD}  (where the pack came from)\nnext: spellbook list\n"
    ));
    text
}

/// Updates the pack the project at `root` recorded, from the address given or else the recorded
/// repository's default branch, and prints what each file got. A stop (no record, a fetch that
/// failed) prints its sentence and exits 2. Files left for the person do not change the exit
/// code: they are listed, and the update is done.
pub(super) fn update(
    root: &Path,
    pack: Option<&str>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32> {
    let address = match pack.map(PackAddress::parse).transpose() {
        Ok(address) => address,
        Err(why) => {
            writeln!(err, "spellbook: {why}")?;
            return Ok(2);
        }
    };
    let project = DiskSorcererDir {
        root: root.to_path_buf(),
    };
    let deps = InstallDeps {
        source: &GitPackSource,
        project: &project,
    };
    match update_pack(&deps, address.as_ref()) {
        Ok(update) => {
            write!(out, "{}", update_text(&update))?;
            Ok(0)
        }
        Err(stop) => {
            writeln!(err, "spellbook: {}", pack_stop_text(&stop))?;
            Ok(2)
        }
    }
}

/// What an update did, one line per file, then what is left for the person.
///
/// Example:
/// ```text
/// pack rust-web updated from 1a2b3c4d5e6f to 9f8e7d6c5b4a:
///   ! .sorcerer/scry.toml  (changed here and in the pack: yours kept, the pack's in .sorcerer/pack-new/scry.toml)
///   - .sorcerer/spellbook/old.toml  (gone from the pack, removed)
///   ~ .sorcerer/spellbook/rules.toml  (updated)
///   + .sorcerer/spellbook/sequences/aggregate.toml  (new in the pack)
/// 1 file to merge by hand: compare it with its copy under .sorcerer/pack-new/, then delete that folder
/// ```
fn update_text(update: &PackUpdate) -> String {
    let updated = match update {
        PackUpdate::AlreadyAt(record) => {
            return format!(
                "pack {} is at {} already: nothing to update\n",
                record.name,
                short(&record.rev)
            );
        }
        PackUpdate::Updated(updated) => updated,
    };
    let mut text = format!(
        "pack {} updated from {} to {}:\n",
        updated.record.name,
        short(&updated.from),
        short(&updated.record.rev)
    );
    for file in &updated.merged {
        text.push_str(&merged_file_text(file));
    }
    text.push_str(&left_for_the_person_text(updated));
    text
}

/// Example: `  ~ .sorcerer/spellbook/rules.toml  (updated)`.
fn merged_file_text(file: &MergedFile) -> String {
    let path = &file.path;
    let pack_new = format!(".sorcerer/{PACK_NEW_DIR}/{path}");
    let (mark, what) = match &file.merge {
        FileMerge::Added(_) => ('+', "new in the pack".to_string()),
        FileMerge::Updated(_) => ('~', "updated".to_string()),
        FileMerge::Removed => ('-', "gone from the pack, removed".to_string()),
        FileMerge::ChangedOnBothSides(_) => (
            '!',
            format!("changed here and in the pack: yours kept, the pack's in {pack_new}"),
        ),
        FileMerge::RemovedHereChangedThere(_) => (
            '!',
            format!("removed here, changed in the pack: the pack's in {pack_new}"),
        ),
        FileMerge::ChangedHereGoneThere => (
            '!',
            "changed here, gone from the pack: yours kept".to_string(),
        ),
    };
    format!("  {mark} .sorcerer/{path}  ({what})\n")
}

/// The closing line: the files marked `!`, or `next: spellbook list` when there are none.
fn left_for_the_person_text(updated: &UpdatedPack) -> String {
    let left = updated
        .merged
        .iter()
        .filter(|file| file.merge.needs_the_person())
        .count();
    match left {
        0 => "next: spellbook list\n".to_string(),
        1 => format!(
            "1 file to merge by hand: compare it with its copy under .sorcerer/{PACK_NEW_DIR}/, then delete that folder\n"
        ),
        _ => format!(
            "{left} files to merge by hand: compare each with its copy under .sorcerer/{PACK_NEW_DIR}/, then delete that folder\n"
        ),
    }
}

/// A commit's first 12 characters, as the lines show it.
fn short(rev: &str) -> String {
    rev.chars().take(12).collect()
}
