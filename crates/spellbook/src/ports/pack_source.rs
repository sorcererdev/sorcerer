//! Where a pack comes from, and the project folder it is copied into.

use crate::domain::pack::{PackAddress, PackStop};

/// A pack fetched: the commit it was taken at, its root `pack.toml` (when it has one) and every
/// plain file under its `.sorcerer/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedPack {
    pub rev: String,
    pub manifest: Option<String>,
    pub files: Vec<PackFile>,
}

/// One file of a pack's `.sorcerer/`: its path there, with `/`, and its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// A pack fetched twice for an update: at the revision the project recorded, and at the one asked
/// for now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackRevisions {
    pub recorded: FetchedPack,
    pub now: FetchedPack,
}

pub trait PackSource {
    /// Fetches the pack at its revision (the default branch when none is given).
    fn fetch(&self, address: &PackAddress) -> Result<FetchedPack, PackStop>;
    /// Fetches the pack at the revision a project recorded (a commit) and at the address's
    /// revision (the default branch when none is given).
    fn fetch_since(&self, address: &PackAddress, recorded: &str)
    -> Result<PackRevisions, PackStop>;
}

/// The project's `.sorcerer/` folder, paths relative to it with `/`.
pub trait SorcererDir {
    /// Whether a file or folder is there.
    fn holds(&self, path: &str) -> bool;
    /// A file's bytes; `None` when no file is there.
    fn read(&self, path: &str) -> Option<Vec<u8>>;
    /// Writes a file, its folders created, over any file there.
    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), PackStop>;
    /// Removes a file, or a folder with all it holds; nothing there is not a failure.
    fn remove(&self, path: &str) -> Result<(), PackStop>;
    /// Every file under a folder, each path relative to that folder with `/`, sorted; none when
    /// the folder is not there.
    fn files_in(&self, folder: &str) -> Vec<String>;
    /// Whether a file may be written or removed at this path: no link on the way to it, nor the
    /// file itself ([`PackStop::ProjectLink`] names the first). Nothing is written.
    fn no_link_at(&self, path: &str) -> Result<(), PackStop>;
}
