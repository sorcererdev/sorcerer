//! The holes still open: each saved place looked for again in its file.

use std::path::{Path, PathBuf};

use sorcerer_core::ports::view::CodebaseView;

use crate::domain::open_hole_places::still_open;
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
    let found = deps
        .holes
        .read()?
        .iter()
        .filter(|hole| in_scope(files, hole))
        .filter_map(|hole| match look_again(deps.view, hole) {
            Looked::Open(now) => Some(*now),
            Looked::Gone | Looked::FileMissing | Looked::Unreadable | Looked::OutOfScope => None,
        })
        .collect();
    Ok(sorted_open_holes(found))
}

/// The open holes, in all files or only in the given ones, by file then line, with the filled
/// ones forgotten: what `spellbook holes` and the editor's marks do. The saved holes are
/// rewritten, under the store's lock, with what is still open. A hole whose file is missing is
/// kept (a stash or a branch switch may bring the file back), and when a file was there but
/// could not be read nothing is forgotten.
///
/// Example: after `new command`, filling `handle` leaves `field` (twice) and `type` open, and
/// `holes.json` no longer lists `handle`.
pub fn open_holes(
    deps: &HolesDeps,
    files: Option<&[PathBuf]>,
) -> sorcerer_core::Result<Vec<OpenHole>> {
    let mut found = Vec::new();
    deps.holes.change(&mut |saved| {
        let looked: Vec<(OpenHole, Looked)> = saved
            .into_iter()
            .map(|hole| match in_scope(files, &hole) {
                true => {
                    let looked = look_again(deps.view, &hole);
                    (hole, looked)
                }
                false => (hole, Looked::OutOfScope),
            })
            .collect();
        found = looked
            .iter()
            .filter_map(|(_, looked)| match looked {
                Looked::Open(now) => Some((**now).clone()),
                _ => None,
            })
            .collect();
        sorted_open_holes(still_kept(looked))
    })?;
    Ok(sorted_open_holes(found))
}

/// The saved holes to keep: each open one at its new line, and every one not looked at or whose
/// file is not there; all of them as they were when a file could not be read.
fn still_kept(looked: Vec<(OpenHole, Looked)>) -> Vec<OpenHole> {
    let every_file_read = !looked
        .iter()
        .any(|(_, looked)| matches!(looked, Looked::Unreadable));
    looked
        .into_iter()
        .filter_map(|(hole, looked)| match (looked, every_file_read) {
            (_, false) | (Looked::FileMissing | Looked::OutOfScope, _) => Some(hole),
            (Looked::Open(now), true) => Some(*now),
            (Looked::Gone | Looked::Unreadable, true) => None,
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
