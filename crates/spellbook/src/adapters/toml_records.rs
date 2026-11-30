//! The records as TOML files under `.sorcerer/spellbook/records/`, read through a view of the
//! project: the files on disk, or in the editor the buffers as they are, so an unsaved edit to a
//! record counts. The folder is listed on disk (the view's listing leaves hidden folders out),
//! so a record never saved is not listed.

use std::path::{Path, PathBuf};

use sorcerer_core::ports::view::CodebaseView;

use crate::domain::aggregate_record::{AggregateRecord, RECORDS_DIR, RecordProblem, record_path};
use crate::ports::records::Records;

pub struct TomlRecords<'v> {
    /// The project as records are read from it: the disk, or the editor's buffers over it.
    pub view: Box<dyn CodebaseView + 'v>,
    /// The project's root, where the records folder is listed.
    pub root: PathBuf,
}

impl TomlRecords<'_> {
    fn read_at(&self, path: &str) -> Result<AggregateRecord, RecordProblem> {
        let text = self.view.text(Path::new(path)).map_err(|e| RecordProblem {
            file: path.to_string(),
            why: e.to_string(),
        })?;
        AggregateRecord::read(&text).map_err(|problem| problem.in_file(path))
    }
}

impl Records for TomlRecords<'_> {
    fn read(&self, feature: &str, root: &str) -> Result<Option<AggregateRecord>, RecordProblem> {
        let path = record_path(feature, root);
        match self.view.exists(Path::new(&path)) {
            true => self.read_at(&path).map(Some),
            false => Ok(None),
        }
    }

    fn all(&self) -> Vec<(String, Result<AggregateRecord, RecordProblem>)> {
        let folder = format!(".sorcerer/spellbook/{RECORDS_DIR}");
        let Ok(entries) = std::fs::read_dir(self.root.join(&folder)) else {
            return Vec::new();
        };
        let mut paths: Vec<String> = entries
            .flatten()
            .filter_map(|entry| entry.file_name().to_str().map(str::to_string))
            .filter(|name| name.ends_with(".toml"))
            .map(|name| format!("{folder}/{name}"))
            .collect();
        paths.sort();
        paths
            .into_iter()
            .map(|path| {
                let read = self.read_at(&path);
                (path, read)
            })
            .collect()
    }
}
