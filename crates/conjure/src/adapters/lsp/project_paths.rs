//! Which file is the project's: the editor's path made relative to the project root.

use std::path::{Path, PathBuf};

use sorcerer_core::adapters::platform::paths::{canonical, names_ignore_case};
use sorcerer_core::domain::fences::Fences;
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::domain::project::Project;

use crate::domain::config::conjure_config;
use crate::domain::edits::NameCase;
use crate::domain::excluded_paths::ExcludedPaths;

/// The path relative to the project's root, written with `/`, when the file is the project's
/// (the nearest project root above it is this project's), whatever its language.
///
/// The editor's path may differ from the canonical one (a symlinked directory, `/var` and
/// `/private/var`), so the comparison is made on the canonical path; a file not on disk yet
/// (a buffer the editor created) is resolved through its folder.
pub(super) fn project_relative(project: &Project, path: &Path) -> Option<PathBuf> {
    let canonical = canonical(path).ok().or_else(|| {
        let folder = canonical(path.parent()?).ok()?;
        Some(folder.join(path.file_name()?))
    })?;
    let directory = canonical.parent()?;
    if Project::root_above(directory)? != project.root {
        return None;
    }
    Some(PathBuf::from(forward_slashes(
        canonical.strip_prefix(&project.root).ok()?,
    )))
}

/// The same, only for a file conjure may write: one of a language it knows (found from the
/// file's name, so no grammar is loaded) that the fences let it write and no `[conjure]
/// exclude` glob matches, as written or through a link (the rule a landing change uses).
pub(super) fn project_file(project: &Project, path: &Path) -> Option<PathBuf> {
    let relative = project_relative(project, path)?;
    project.languages.for_path(&relative)?;
    let fences = Fences::for_project(project).ok()?;
    let name_case = if names_ignore_case(&project.root) {
        NameCase::Ignored
    } else {
        NameCase::Matters
    };
    let excluded = conjure_config(project)
        .ok()
        .and_then(|config| ExcludedPaths::from_config(&config, name_case).ok())
        .is_some_and(|excluded| excluded.excludes(&relative, &fences));
    (fences.allows_writing(&relative) && !excluded).then_some(relative)
}
