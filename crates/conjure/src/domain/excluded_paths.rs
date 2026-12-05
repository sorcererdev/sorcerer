//! The files `[conjure] exclude` keeps conjure away from: one rule for the menu, the command,
//! the command line and the landing of a change.

use std::path::Path;

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use sorcerer_core::domain::fences::Fences;
use sorcerer_core::domain::paths::forward_slashes;

use super::config::ConjureConfig;
use super::edits::NameCase;

/// The `exclude` globs of the settings, ready to match paths.
pub struct ExcludedPaths(GlobSet);

impl ExcludedPaths {
    /// The globs of `config.exclude`; globs ignore case where the file system does. The error
    /// says which glob does not parse.
    pub fn from_config(config: &ConjureConfig, name_case: NameCase) -> Result<Self, String> {
        let mut builder = GlobSetBuilder::new();
        for pattern in &config.exclude {
            let glob = GlobBuilder::new(pattern)
                .case_insensitive(name_case == NameCase::Ignored)
                .build()
                .map_err(|e| e.to_string())?;
            builder.add(glob);
        }
        builder.build().map(Self).map_err(|e| e.to_string())
    }

    /// Whether the file (a path from the project's root) is excluded, as written or once its
    /// symlinks are resolved, so a link into `gen/` is excluded when `gen/**` is.
    ///
    /// Example: with `exclude = ["gen/**"]`, both `gen/api.py` and `src/link.py`, a link to
    /// `gen/api.py`, are excluded.
    pub fn excludes(&self, relative: &Path, fences: &Fences) -> bool {
        let resolved = fences
            .relative(relative)
            .unwrap_or_else(|| relative.to_path_buf());
        self.0.is_match(forward_slashes(relative)) || self.0.is_match(forward_slashes(&resolved))
    }
}
