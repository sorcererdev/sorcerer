//! The workspace on disk: new files only, inside the project, off the fences. The one exception
//! is spellbook's own aggregate records, under `.sorcerer/spellbook/records/`, which a plan
//! writes past the fence on `.sorcerer/` (never through a link).

use std::fs::OpenOptions;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use sorcerer_core::domain::fences::Fences;

use crate::domain::aggregate_record::is_a_record_path;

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
    /// Whether a path relative to the root may be written: the fences allow it, or it is an
    /// aggregate's record and no folder on the way to it, nor the file, is a link.
    fn may_write(&self, path: &Path) -> bool {
        let full = self.root.join(path);
        if self.fences.allows(&full) {
            return true;
        }
        let is_a_link = |at: &Path| {
            std::fs::symlink_metadata(at).is_ok_and(|meta| meta.file_type().is_symlink())
        };
        is_a_record_path(path)
            && !full
                .ancestors()
                .take_while(|at| *at != self.root)
                .any(is_a_link)
    }
}
