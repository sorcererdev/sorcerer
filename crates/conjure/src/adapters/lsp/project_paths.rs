//! Which file is the project's: the editor's path made relative to the project root.

use std::path::{Path, PathBuf};

use globset::GlobBuilder;
use sorcerer_core::adapters::platform::paths::{canonical, names_ignore_case};
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::domain::project::Project;

use crate::domain::config::{ConjureConfig, conjure_config};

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

/// The same, only for a file conjure may write: one of a language it knows (a README is not
/// conjure's) that no `[conjure] exclude` glob matches. The language is found from the file's
/// name, so no grammar is loaded.
pub(super) fn project_file(project: &Project, path: &Path) -> Option<PathBuf> {
    let relative = project_relative(project, path)?;
    project.languages.for_path(&relative)?;
    let excluded = conjure_config(project)
        .ok()
        .is_some_and(|config| excludes(&config, project, &relative));
    (!excluded).then_some(relative)
}

/// Whether one of the settings' `exclude` globs matches the file (ignoring case where the
/// file system does). A glob that does not parse matches nothing: running the command says so.
fn excludes(config: &ConjureConfig, project: &Project, file: &Path) -> bool {
    let name = forward_slashes(file);
    let ignoring_case = names_ignore_case(&project.root);
    config.exclude.iter().any(|pattern| {
        GlobBuilder::new(pattern)
            .case_insensitive(ignoring_case)
            .build()
            .is_ok_and(|glob| glob.compile_matcher().is_match(&name))
    })
}
