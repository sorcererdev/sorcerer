//! Fences: the paths a researcher may never read or send to a model.
//! Secrets (`.env*` anywhere, but for the committed templates `.env.example`, `.env.sample`
//! and `.env.template`), sorcerer's own state (`.sorcerer/`, which
//! holds other findings and the ledger), git's internals, anything outside
//! the root (a symlink out, `..`), and the user's `[model] not_evidence`
//! globs. A path is resolved (symlinks, `..`) before it is matched, and
//! matching ignores case. When a path cannot be resolved for certain, it is
//! fenced.
//!
//! One place inside `.sorcerer/` is not fenced: the notes, `.sorcerer/notes/`. They are the
//! person's and the lackey's working files, read and worked on like any other file. The
//! carve-out is judged on the resolved path, so a link inside the notes onto `.sorcerer/state/`
//! stays fenced, and the other fences (`.env*`, `not_evidence`) still hold inside the notes.

use std::path::{Component, Path, PathBuf};

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};

use crate::{Error, Result};

/// Paths fenced in every project: secret files (`.env`, `.env.local`, … anywhere), sorcerer's
/// own state, and git's internals.
pub const ALWAYS: &[&str] = &[ENV_FENCE, SORCERER_DIR_FENCE, ".git/**"];

/// The fence over secret files: `.env` and anything starting with `.env`, in any directory.
pub const ENV_FENCE: &str = "**/.env*";

/// The file names that look like secrets but are committed templates with no values in them.
/// They are let through the `.env*` fence (and only that one: a `not_evidence` entry still
/// fences them). Matched ignoring case.
pub const ENV_TEMPLATE_NAMES: [&str; 3] = [".env.example", ".env.sample", ".env.template"];

/// The fence over sorcerer's own directory, which the notes are carved out of.
pub const SORCERER_DIR_FENCE: &str = ".sorcerer/**";

/// Where notes live, relative to the root: the one directory under `.sorcerer/` that is not
/// fenced.
pub const NOTES_DIR: &str = ".sorcerer/notes";

/// The paths of one project that no model may read or be sent.
#[derive(Debug, Clone)]
pub struct Fences {
    pub(crate) root: PathBuf,
    /// Every fence but sorcerer's own directory and the `.env*` secrets.
    globs: GlobSet,
    /// `**/.env*`, which holds everywhere but for the committed templates (`.env.example`).
    env_files: GlobSet,
    /// `.sorcerer/**`, which holds everywhere but in the notes.
    sorcerer_dir: GlobSet,
    patterns: Vec<String>,
}

impl Fences {
    /// The fences of the project at `root` (a path with its symlinks already resolved): the
    /// [`ALWAYS`] patterns plus the user's `[model] not_evidence` entries from
    /// `.sorcerer/config.toml`.
    ///
    /// An entry with no glob characters names a file or a directory and fences everything under
    /// it too, so `docs/plans` fences `docs/plans/today.md`. Matching ignores case. An entry that
    /// is not a valid glob is a config error.
    pub fn new(root: PathBuf, not_evidence: &[String]) -> Result<Fences> {
        let patterns: Vec<String> = ALWAYS
            .iter()
            .map(|pattern| pattern.to_string())
            .chain(not_evidence.iter().flat_map(|entry| directory_style(entry)))
            .collect();
        let special = |pattern: &String| pattern == SORCERER_DIR_FENCE || pattern == ENV_FENCE;
        let (_, others): (Vec<String>, Vec<String>) = patterns.iter().cloned().partition(special);
        let only = |wanted: &str| -> Vec<String> {
            patterns
                .iter()
                .filter(|pattern| pattern.as_str() == wanted)
                .cloned()
                .collect()
        };
        Ok(Fences {
            root,
            globs: case_insensitive_globs(&others)?,
            env_files: case_insensitive_globs(&only(ENV_FENCE))?,
            sorcerer_dir: case_insensitive_globs(&only(SORCERER_DIR_FENCE))?,
            patterns,
        })
    }

    /// Whether a path, relative to the root and already resolved, may be read and sent.
    /// The empty path (the root itself) never may. [`Fences::allows`] takes any path and
    /// resolves it first.
    ///
    /// A committed template (`.env.example`, `.env.sample`, `.env.template`) may be, wherever it
    /// is; `.env`, `.env.local` and every other `.env*` may not.
    ///
    /// Example: `.sorcerer/notes/plan.md` may be; `.sorcerer/state/ledger.jsonl`,
    /// `.sorcerer/notes/.env` and `.sorcerer/notes/../config.toml` (not resolved) may not.
    pub fn allows_relative(&self, rel: &Path) -> bool {
        !rel.as_os_str().is_empty()
            && !self.globs.is_match(rel)
            && (is_env_template(rel) || !self.env_files.is_match(rel))
            && (is_in_notes(rel) || !self.sorcerer_dir.is_match(rel))
    }

    /// Whether a resolved path, relative to the root, is held by no fence but sorcerer's own
    /// directory: the `.env*` secrets and the user's `not_evidence` globs still hold. For the few
    /// files of sorcerer's own that a tool reads or writes by name (see
    /// [`Fences::allows_own_file`]).
    ///
    /// Example: `.sorcerer/spellbook/records/workouts.workout.toml` is; with `not_evidence =
    /// ["**/*.toml"]`, or as `.sorcerer/spellbook/.env`, it is not.
    pub fn allows_relative_past_sorcerer_dir(&self, rel: &Path) -> bool {
        !rel.as_os_str().is_empty()
            && !self.globs.is_match(rel)
            && (is_env_template(rel) || !self.env_files.is_match(rel))
    }

    /// The fence patterns as text, to turn into `claude`'s deny rules (see
    /// `Fences::deny_patterns`, which carves the notes out of `.sorcerer/**`) and to tell one
    /// walk's fences from another's.
    pub fn patterns(&self) -> Vec<String> {
        self.patterns.clone()
    }

    /// The fences as a model is told them: the patterns, with the notes named as the exception
    /// to `.sorcerer/**`.
    ///
    /// Example: `**/.env*, .sorcerer/** (except .sorcerer/notes/), .git/**`.
    pub fn described(&self) -> String {
        self.patterns
            .iter()
            .map(|pattern| match pattern.as_str() {
                SORCERER_DIR_FENCE => format!("{SORCERER_DIR_FENCE} (except {NOTES_DIR}/)"),
                _ => pattern.clone(),
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The project root the fences are relative to.
    pub fn root(&self) -> &Path {
        &self.root
    }
}

/// Whether the path's file is a committed `.env` template (`config/.env.example`), by name,
/// ignoring case.
fn is_env_template(rel: &Path) -> bool {
    rel.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            ENV_TEMPLATE_NAMES
                .iter()
                .any(|template| template.eq_ignore_ascii_case(name))
        })
}

/// Whether a resolved path, relative to the root, is the notes directory or inside it. Names
/// are compared exactly: the fences ignore case to fence more, and the exception must not
/// unfence more, so on a case-sensitive file system `.sorcerer/Notes/` stays fenced (on macOS
/// and Windows a resolved path carries each existing name as it is on disk). A path with `.` or
/// `..` in it never is (the path must be resolved first).
///
/// Example: `.sorcerer/notes/plan.md` and `.sorcerer/notes` are; `.sorcerer/Notes/x.md`,
/// `.sorcerer/notes2/x.md`, `.sorcerer/state/notes/x.md` and `.sorcerer/notes/../state` are
/// not.
pub fn is_in_notes(rel: &Path) -> bool {
    let names: Option<Vec<&std::ffi::OsStr>> = rel
        .components()
        .map(|component| match component {
            Component::Normal(name) => Some(name),
            _ => None,
        })
        .collect();
    let Some(names) = names else {
        return false;
    };
    let notes = NOTES_DIR.split('/');
    names.len() >= 2
        && names
            .iter()
            .zip(notes)
            .all(|(name, wanted)| name.to_str() == Some(wanted))
}

/// Whether a path from the root is a guide of one of spellbook's generators, named plainly:
/// `.sorcerer/spellbook/generators/<generator>/guidance/<name>.md`, with no `.`, `..` or folder
/// more. Spellbook writes this path into the holes it makes, and conjure reads the guide a hole
/// names only when it has this shape. Names are compared exactly.
///
/// Example: `.sorcerer/spellbook/generators/persistence/guidance/mapping.md` is;
/// `.sorcerer/spellbook/generators/persistence/guidance/../generator.toml`,
/// `.sorcerer/spellbook/generators/persistence/guidance/mapping.txt` and
/// `.sorcerer/state/guidance/mapping.md` are not.
pub fn is_a_spellbook_guide(rel: &Path) -> bool {
    let names: Option<Vec<&str>> = rel
        .components()
        .map(|component| match component {
            Component::Normal(name) => name.to_str(),
            _ => None,
        })
        .collect();
    matches!(
        names.as_deref(),
        Some([".sorcerer", "spellbook", "generators", generator, "guidance", file])
            if !generator.is_empty() && file.len() > ".md".len() && file.ends_with(".md")
    )
}

/// The patterns for one `not_evidence` entry. A glob stays as it is; a plain path (`docs/plans`,
/// `notes/`) becomes two patterns, the path itself and everything under it:
/// `["docs/plans", "docs/plans/**"]`.
fn directory_style(entry: &str) -> Vec<String> {
    if entry.contains(['*', '?', '[', '{']) {
        return vec![entry.to_string()];
    }
    let bare = entry.trim_end_matches('/');
    vec![bare.to_string(), format!("{bare}/**")]
}

/// One glob set matching any of the patterns, ignoring case; `*` also crosses `/`.
fn case_insensitive_globs(patterns: &[String]) -> Result<GlobSet> {
    let globs = patterns
        .iter()
        .try_fold(GlobSetBuilder::new(), |mut set, pattern| {
            set.add(case_insensitive_glob(pattern)?);
            Ok::<_, Error>(set)
        })?;
    globs.build().map_err(|e| config_error(e.to_string()))
}

fn case_insensitive_glob(pattern: &str) -> Result<globset::Glob> {
    GlobBuilder::new(pattern)
        .case_insensitive(true)
        .literal_separator(false)
        .build()
        .map_err(|e| config_error(format!("[model] not_evidence: {e}")))
}

fn config_error(why: String) -> Error {
    Error::Config {
        file: PathBuf::from(".sorcerer/config.toml"),
        why,
    }
}
