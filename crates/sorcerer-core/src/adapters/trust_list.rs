//! The user's list of trusted projects: `trusted.toml` in the user's sorcerer config directory.
//!
//! A project whose own files set something that runs code or moves the API key
//! (`domain/trust.rs`) is acted on by an editor's server only once its root is on this list.
//! The file reads `projects = ["/abs/root", …]`, sorted, and is written whole to a temporary
//! file beside it and renamed over it, so a reader never sees half a list.
//!
//! Beside it, `trusted-commands.toml` keeps, for each root, a digest of the commands the user
//! saw when trusting it (spellbook's checks). A product that runs such commands compares the
//! digest with the commands now, so a `git pull` or a pack update that changes them asks for
//! trust again. It is a file of its own so that a `trusted.toml` stays readable by older
//! versions.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::adapters::platform::dirs::user_config_dir;
use crate::ports::env::Env;
use crate::{Error, Result};

/// The trusted-projects file. Making one reads nothing; each question reads the file afresh,
/// so a `scry trust` in a terminal is seen by a server already running.
#[derive(Debug, Clone)]
pub struct TrustList {
    file: PathBuf,
    commands: PathBuf,
}

/// What `trusted.toml` holds.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TrustedFile {
    #[serde(default)]
    projects: BTreeSet<String>,
}

/// What `trusted-commands.toml` holds: by root, the digest of the commands trusted there.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TrustedCommandsFile {
    #[serde(default)]
    projects: BTreeMap<String, String>,
}

impl TrustList {
    /// The user's list: `sorcerer/trusted.toml` in the user's config directory
    /// (`~/.config/sorcerer/trusted.toml` on Linux, `%APPDATA%\sorcerer\trusted.toml` on
    /// Windows). `None` when the environment names no config directory, so there is no place
    /// to keep it.
    pub fn user(env: &dyn Env) -> Option<TrustList> {
        let base = user_config_dir(env)?;
        Some(TrustList::at(&base.join("sorcerer")))
    }

    /// A list kept as `trusted.toml` in any directory, for tests.
    pub fn at(dir: &Path) -> TrustList {
        TrustList {
            file: dir.join("trusted.toml"),
            commands: dir.join("trusted-commands.toml"),
        }
    }

    /// Where the list is kept.
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Whether a project root is on the list. A list that cannot be read trusts nothing.
    pub fn is_trusted(&self, root: &Path) -> bool {
        self.read()
            .is_ok_and(|list| list.projects.contains(&root_key(root)))
    }

    /// Puts a project root on the list; trusting it twice is the same as once.
    pub fn trust(&self, root: &Path) -> Result<()> {
        let mut list = self.read()?;
        list.projects.insert(root_key(root));
        self.write(&list)
    }

    /// Puts a project root on the list with the digest of the commands the user saw (say, a
    /// SHA-256 over spellbook's check commands), in place of any digest before.
    pub fn trust_commands(&self, root: &Path, digest: &str) -> Result<()> {
        self.trust(root)?;
        let mut commands = self.read_commands()?;
        commands.projects.insert(root_key(root), digest.to_string());
        write_whole(&self.commands, &commands)
    }

    /// Whether a project root is on the list with exactly this digest of its commands: false
    /// when the commands changed since the user trusted them, or were never trusted this way.
    pub fn commands_trusted(&self, root: &Path, digest: &str) -> bool {
        self.is_trusted(root)
            && self.read_commands().is_ok_and(|file| {
                file.projects.get(&root_key(root)).map(String::as_str) == Some(digest)
            })
    }

    /// Takes a project root off the list, with its commands' digest. Answers whether it was
    /// there.
    pub fn revoke(&self, root: &Path) -> Result<bool> {
        let mut list = self.read()?;
        let was_there = list.projects.remove(&root_key(root));
        if was_there {
            self.write(&list)?;
        }
        let mut commands = self.read_commands()?;
        if commands.projects.remove(&root_key(root)).is_some() {
            write_whole(&self.commands, &commands)?;
        }
        Ok(was_there)
    }

    /// The list as it is on disk; a missing file is an empty list.
    fn read(&self) -> Result<TrustedFile> {
        read_or_default(&self.file)
    }

    fn write(&self, list: &TrustedFile) -> Result<()> {
        write_whole(&self.file, list)
    }

    /// The commands' digests as they are on disk; a missing file holds none.
    fn read_commands(&self) -> Result<TrustedCommandsFile> {
        read_or_default(&self.commands)
    }
}

/// A TOML file read whole; a missing file is the default.
fn read_or_default<T: Default + serde::de::DeserializeOwned>(file: &Path) -> Result<T> {
    match std::fs::read_to_string(file) {
        Ok(text) => toml::from_str(&text).map_err(|e| Error::Config {
            file: file.to_path_buf(),
            why: e.message().to_string(),
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(Error::io(file, e)),
    }
}

/// Writes the whole value beside the file, then renames it over the file.
fn write_whole<T: Serialize>(file: &Path, value: &T) -> Result<()> {
    let dir = file.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir).map_err(|e| Error::io(dir, e))?;
    let text = toml::to_string(value).map_err(|e| Error::Config {
        file: file.to_path_buf(),
        why: e.to_string(),
    })?;
    let beside = file.with_extension("toml.tmp");
    std::fs::write(&beside, text).map_err(|e| Error::io(&beside, e))?;
    std::fs::rename(&beside, file).map_err(|e| Error::io(file, e))
}

/// How a root is written in the list: its path as text.
fn root_key(root: &Path) -> String {
    root.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::project::Project;

    #[test]
    fn the_list_round_trips_and_stays_sorted() {
        let dir = tempfile::TempDir::new().unwrap();
        let list = TrustList::at(dir.path());
        list.trust(Path::new("/b")).unwrap();
        list.trust(Path::new("/a")).unwrap();
        let text = std::fs::read_to_string(dir.path().join("trusted.toml")).unwrap();
        assert_eq!(text.trim(), "projects = [\"/a\", \"/b\"]");
        assert!(list.is_trusted(Path::new("/a")));
        assert!(list.revoke(Path::new("/a")).unwrap());
        assert!(!list.revoke(Path::new("/a")).unwrap());
        assert!(!list.is_trusted(Path::new("/a")));
        assert!(list.is_trusted(Path::new("/b")));
    }

    #[test]
    fn commands_are_trusted_only_with_the_digest_they_were_trusted_with() {
        let dir = tempfile::TempDir::new().unwrap();
        let list = TrustList::at(dir.path());
        assert!(!list.commands_trusted(Path::new("/a"), "sha256:1"));
        list.trust(Path::new("/a")).unwrap();
        assert!(!list.commands_trusted(Path::new("/a"), "sha256:1"));
        list.trust_commands(Path::new("/a"), "sha256:1").unwrap();
        assert!(list.commands_trusted(Path::new("/a"), "sha256:1"));
        assert!(!list.commands_trusted(Path::new("/a"), "sha256:2"));
        let text = std::fs::read_to_string(dir.path().join("trusted.toml")).unwrap();
        assert_eq!(text.trim(), "projects = [\"/a\"]");
        assert!(list.revoke(Path::new("/a")).unwrap());
        list.trust(Path::new("/a")).unwrap();
        assert!(!list.commands_trusted(Path::new("/a"), "sha256:1"));
    }

    #[test]
    fn a_missing_list_trusts_nothing_and_a_broken_one_refuses_to_be_written() {
        let dir = tempfile::TempDir::new().unwrap();
        let list = TrustList::at(dir.path());
        assert!(!list.is_trusted(Path::new("/a")));
        std::fs::write(dir.path().join("trusted.toml"), "projects = [").unwrap();
        assert!(!list.is_trusted(Path::new("/a")));
        assert!(list.trust(Path::new("/a")).is_err());
        assert!(list.revoke(Path::new("/a")).is_err());
    }

    #[test]
    fn a_symlink_and_its_target_are_one_project() {
        let dir = tempfile::TempDir::new().unwrap();
        let target = dir.path().join("target");
        std::fs::create_dir_all(target.join(".sorcerer")).unwrap();
        let link = dir.path().join("link");
        crate::adapters::platform::paths::link_to(&target, &link).unwrap();
        let list = TrustList::at(&dir.path().join("config"));
        list.trust(&Project::open(&link).unwrap().root).unwrap();
        assert!(list.is_trusted(&Project::open(&target).unwrap().root));
    }
}
