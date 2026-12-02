//! The workspace on disk: new files only, inside the project, off the fences, and nothing in
//! `.sorcerer/` but spellbook's own files: the aggregate records, under
//! `.sorcerer/spellbook/records/`, and the list of owned files, `.sorcerer/spellbook/owned.toml`
//! (places the fences leave open; never through a link, never past the person's
//! `not_evidence`).

use std::fs::OpenOptions;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use sorcerer_core::domain::fences::Fences;

use crate::domain::aggregate_record::is_a_record_path;
use crate::domain::owned_files::is_owned_files_path;

use crate::ports::workspace::{Workspace, WriteRefused};

pub struct DiskWorkspace {
    pub root: PathBuf,
    pub fences: Fences,
}

impl Workspace for DiskWorkspace {
    /// Refuses a path the fences do not allow once its links are followed, creates the folders,
    /// and opens the file only if it is not there yet, so a file that appeared after the plan
    /// is never overwritten.
    fn write_new(&self, path: &Path, bytes: &[u8]) -> Result<(), WriteRefused> {
        let full = self.root.join(path);
        if !self.may_write(path) {
            return Err(WriteRefused::Fenced);
        }
        if let Some(folder) = full.parent() {
            std::fs::create_dir_all(folder).map_err(|e| WriteRefused::Disk(e.to_string()))?;
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&full)
            .map_err(|e| match e.kind() {
                ErrorKind::AlreadyExists => WriteRefused::Exists,
                _ => WriteRefused::Disk(e.to_string()),
            })?;
        file.write_all(bytes)
            .map_err(|e| WriteRefused::Disk(e.to_string()))
    }

    fn could_write_new(&self, path: &Path) -> Result<(), WriteRefused> {
        if !self.may_write(path) {
            return Err(WriteRefused::Fenced);
        }
        match std::fs::symlink_metadata(self.root.join(path)) {
            Ok(_) => Err(WriteRefused::Exists),
            Err(_) => Ok(()),
        }
    }

    fn still_holds(&self, path: &Path, before: &str) -> Result<(), WriteRefused> {
        let full = self.root.join(path);
        if !self.may_write(path) {
            return Err(WriteRefused::Fenced);
        }
        match std::fs::read_to_string(&full) {
            Ok(now) if now == before => Ok(()),
            _ => Err(WriteRefused::Changed),
        }
    }

    fn write_changed(&self, path: &Path, before: &str, after: &str) -> Result<(), WriteRefused> {
        self.still_holds(path, before)?;
        std::fs::write(self.root.join(path), after).map_err(|e| WriteRefused::Disk(e.to_string()))
    }
}

impl DiskWorkspace {
    /// Whether a path relative to the root may be written: the fences allow writing there (they
    /// follow links, hold `.env*` and the person's `not_evidence` everywhere, and keep
    /// generated files out of `.sorcerer/`), or it is spellbook's own file (an aggregate's
    /// record, `owned.toml`), which the fences allow and which no link on the way moves
    /// elsewhere.
    fn may_write(&self, path: &Path) -> bool {
        let full = self.root.join(path);
        self.fences.allows_writing(&full)
            || ((is_a_record_path(path) || is_owned_files_path(path))
                && self.fences.allows(&full)
                && self.fences.relative(path).is_some_and(|rel| rel == path))
    }
}
