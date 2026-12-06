//! The holes still open: each saved place looked for again in its file.

use std::path::{Path, PathBuf};

use sorcerer_core::ports::view::CodebaseView;

use crate::domain::open_hole_places::{lines_kept, still_open};
use crate::domain::record::{OpenHole, sorted_open_holes};
use crate::ports::holes_store::HolesStore;

/// What finding the open holes reads.
pub struct HolesDeps<'a> {
    pub view: &'a dyn CodebaseView,
    pub holes: &'a dyn HolesStore,
}

/// The open holes, in all files or only in the given ones, by file then line, with nothing
/// written: what a question such as a checklist asks. Each saved place is looked for again in
/// its file and listed at its current line while its placeholder is there.
///
/// Example: with `handle` filled in the editor but not saved, the view as edited lists `field`
/// (twice) and `type`, and `holes.json` still lists `handle` too.
pub fn holes_still_open(
    deps: &HolesDeps,
    files: Option<&[PathBuf]>,
) -> sorcerer_core::Result<Vec<OpenHole>> {
    let found = looked_at_all(deps, deps.holes.read()?, files)
        .into_iter()
        .filter_map(|(_, looked)| match looked {
            Looked::Open(now) => Some(*now),
            _ => None,
        })
        .collect();
    Ok(sorted_open_holes(found))
}

/// The open holes, in all files or only in the given ones, by file then line: what
/// `spellbook holes` and the editor's marks do. The saved holes are rewritten, under the store's
/// lock, with each open one at its current line. A filled hole stays saved, so putting its
/// placeholder back (undo in the editor) opens it again on the next look, wherever in the file it
/// is by then. A hole whose file is gone (deleted or renamed) is dropped: it can never be open
/// again.
///
/// Example: after `new command`, filling `handle` leaves `field` (twice) and `type` open, and
/// `holes.json` still lists `handle`; undoing the fill lists it again.
pub fn open_holes(
    deps: &HolesDeps,
    files: Option<&[PathBuf]>,
) -> sorcerer_core::Result<Vec<OpenHole>> {
    let mut found = Vec::new();
    deps.holes.change(&mut |saved| {
        let looked = looked_at_all(deps, saved, files);
        found = looked
            .iter()
            .filter_map(|(_, looked)| match looked {
                Looked::Open(now) => Some((**now).clone()),
                _ => None,
            })
            .collect();
        sorted_open_holes(still_saved(looked))
    })?;
    Ok(sorted_open_holes(found))
}

/// Each saved hole looked at again: in the files asked about, or everywhere, with each line kept
/// by one hole only (`lines_kept`).
fn looked_at_all(
    deps: &HolesDeps,
    saved: Vec<OpenHole>,
    files: Option<&[PathBuf]>,
) -> Vec<(OpenHole, Looked)> {
    let looked: Vec<Looked> = saved
        .iter()
        .map(|hole| match in_scope(files, hole) {
            true => look_again(deps.view, hole),
            false => Looked::OutOfScope,
        })
        .collect();
    let found: Vec<(&OpenHole, Option<u32>)> = saved
        .iter()
        .zip(&looked)
        .map(|(hole, looked)| match looked {
            Looked::Open(now) => (hole, Some(now.line)),
            _ => (hole, None),
        })
        .collect();
    let kept = lines_kept(&found);
    let looked = looked
        .into_iter()
        .zip(kept)
        .map(|(looked, kept)| match (looked, kept) {
            (Looked::Open(_), None) => Looked::Gone,
            (looked, _) => looked,
        })
        .collect::<Vec<_>>();
    saved.into_iter().zip(looked).collect()
}

/// The saved holes to keep: each open one at its new line, a filled one as it was (its
/// placeholder may come back), and none whose file is not there any more.
fn still_saved(looked: Vec<(OpenHole, Looked)>) -> Vec<OpenHole> {
    looked
        .into_iter()
        .filter_map(|(hole, looked)| match looked {
            Looked::Open(now) => Some(*now),
            Looked::FileMissing => None,
            Looked::Gone | Looked::Unreadable | Looked::OutOfScope => Some(hole),
        })
        .collect()
}

fn in_scope(files: Option<&[PathBuf]>, hole: &OpenHole) -> bool {
    files.is_none_or(|files| files.iter().any(|f| same_file(f, &hole.file)))
}

enum Looked {
    Open(Box<OpenHole>),
    Gone,
    FileMissing,
    Unreadable,
    /// The hole is not in the files asked about.
    OutOfScope,
}

fn look_again(view: &dyn CodebaseView, hole: &OpenHole) -> Looked {
    let path = Path::new(&hole.file);
    if !view.exists(path) {
        return Looked::FileMissing;
    }
    let Ok(text) = view.text(path) else {
        return Looked::Unreadable;
    };
    match still_open(hole, &text) {
        Some(line) => Looked::Open(Box::new(OpenHole {
            line,
            ..hole.clone()
        })),
        None => Looked::Gone,
    }
}

/// Whether a path given on the command line names the hole's file (relative, `/` or `\`).
fn same_file(given: &Path, file: &str) -> bool {
    let given = given.to_string_lossy().replace('\\', "/");
    given.trim_start_matches("./") == file
}
