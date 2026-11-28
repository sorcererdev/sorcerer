//! The last timestamp issued, as a file: `.sorcerer/state/spellbook/timestamp`, holding one line
//! such as `20261128185719`.

use std::path::PathBuf;

use sorcerer_core::domain::project::Project;
use sorcerer_core::{Error, Result};

use crate::domain::timestamp::Timestamp;
use crate::ports::issued_timestamps::IssuedTimestamps;

#[derive(Debug, Clone)]
pub struct TimestampFile {
    pub path: PathBuf,
}

impl TimestampFile {
    /// The project's file (it and its folder are made when the first timestamp is kept).
    pub fn for_project(project: &Project) -> Result<TimestampFile> {
        Ok(TimestampFile {
            path: project.state_dir()?.join("spellbook/timestamp"),
        })
    }
}

impl IssuedTimestamps for TimestampFile {
    /// A missing or unreadable file is none kept: the next timestamp is the clock's.
    fn last(&self) -> Option<Timestamp> {
        let text = std::fs::read_to_string(&self.path).ok()?;
        Timestamp::parse(&text)
    }

    fn keep(&self, issued: Timestamp) -> Result<()> {
        if let Some(folder) = self.path.parent() {
            std::fs::create_dir_all(folder).map_err(|e| Error::io(folder, e))?;
        }
        std::fs::write(&self.path, format!("{}\n", issued.text()))
            .map_err(|e| Error::io(&self.path, e))
    }
}
