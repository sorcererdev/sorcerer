//! A project's `.sorcerer/` folder on disk, for installing a pack into it and updating it.

use std::path::PathBuf;

use crate::domain::pack::PackStop;
use crate::ports::pack_source::SorcererDir;

/// The `.sorcerer/` folder under a project's root.
pub struct DiskSorcererDir {
    pub root: PathBuf,
}

impl DiskSorcererDir {
    fn full(&self, path: &str) -> PathBuf {
        path.split('/')
            .fold(self.root.join(".sorcerer"), |full, part| full.join(part))
    }
}

impl SorcererDir for DiskSorcererDir {
    fn holds(&self, path: &str) -> bool {
        self.full(path).exists()
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(self.full(path)).ok()
    }

    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), PackStop> {
        let full = self.full(path);
        let refused = |e: std::io::Error| PackStop::Disk(format!(".sorcerer/{path}: {e}"));
        if let Some(folder) = full.parent() {
            std::fs::create_dir_all(folder).map_err(refused)?;
        }
        std::fs::write(&full, bytes).map_err(refused)
    }

    fn remove(&self, path: &str) -> Result<(), PackStop> {
        let full = self.full(path);
        let removed = match std::fs::symlink_metadata(&full) {
            Err(_) => return Ok(()),
            Ok(found) if found.is_dir() => std::fs::remove_dir_all(&full),
            Ok(_) => std::fs::remove_file(&full),
        };
        removed.map_err(|e| PackStop::Disk(format!(".sorcerer/{path}: {e}")))?;
        self.remove_emptied_folders(&full);
        Ok(())
    }
}

impl DiskSorcererDir {
    /// Removes the folders a removal left empty, up to `.sorcerer/`: a generator the pack dropped
    /// leaves no empty folder behind, which would read as a generator without its
    /// `generator.toml`.
    fn remove_emptied_folders(&self, removed: &std::path::Path) {
        let top = self.root.join(".sorcerer");
        let emptied = removed
            .ancestors()
            .skip(1)
            .take_while(|folder| *folder != top && folder.starts_with(&top));
        for folder in emptied {
            // remove_dir refuses a folder that still holds something, which ends the climb
            if std::fs::remove_dir(folder).is_err() {
                break;
            }
        }
    }
}
