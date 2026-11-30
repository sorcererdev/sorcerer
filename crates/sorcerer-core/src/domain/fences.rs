//! Fences: the paths a researcher may never read or send to a model.
//! Secrets (`.env*` anywhere, but for the committed templates `.env.example`, `.env.sample`
//! and `.env.template`), the tools' memory (`.sorcerer/state/`, which holds other findings,
//! the ledger and the journals), git's internals, anything outside the root (a symlink out,
//! `..`), and the user's `[model] not_evidence` globs. A path is resolved (symlinks, `..`)
//! before it is matched, and matching ignores case. When a path cannot be resolved for
//! certain, it is fenced.
//!
//! The rest of `.sorcerer/` is the project's own committed config and working files (the notes,
//! spellbook's generators, guides and records, `scry.toml`, `config.toml`), read like any other
//! file. The rule for every tool: keep your memory under `.sorcerer/state/`. A link anywhere
//! onto `.sorcerer/state/` resolves into it and stays fenced.

use std::path::{Component, Path, PathBuf};

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};

use crate::{Error, Result};

/// Paths fenced in every project: secret files (`.env`, `.env.local`, … anywhere), the tools'
/// memory (the state directory and everything in it), and git's internals.
pub const ALWAYS: &[&str] = &[ENV_FENCE, STATE_DIR, STATE_DIR_FENCE, ".git/**"];

/// The fence over secret files: `.env` and anything starting with `.env`, in any directory.
pub const ENV_FENCE: &str = "**/.env*";

/// The file names that look like secrets but are committed templates with no values in them.
/// They are let through the `.env*` fence (and only that one: a `not_evidence` entry still
/// fences them). Matched ignoring case.
pub const ENV_TEMPLATE_NAMES: [&str; 3] = [".env.example", ".env.sample", ".env.template"];

/// Where the tools keep their memory, relative to the root: the one directory under
/// `.sorcerer/` that is fenced.
pub const STATE_DIR: &str = ".sorcerer/state";

/// The fence over everything in the state directory.
pub const STATE_DIR_FENCE: &str = ".sorcerer/state/**";

/// Where notes live, relative to the root.
pub const NOTES_DIR: &str = ".sorcerer/notes";

/// The paths of one project that no model may read or be sent.
#[derive(Debug, Clone)]
pub struct Fences {
    pub(crate) root: PathBuf,
    /// Every fence but the `.env*` secrets.
    globs: GlobSet,
    /// `**/.env*`, which holds everywhere but for the committed templates (`.env.example`).
    env_files: GlobSet,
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
        let (env, others): (Vec<String>, Vec<String>) = patterns
            .iter()
            .cloned()
            .partition(|pattern| pattern == ENV_FENCE);
        Ok(Fences {
            root,
            globs: case_insensitive_globs(&others)?,
            env_files: case_insensitive_globs(&env)?,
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
    /// Example: `.sorcerer/notes/plan.md`, `.sorcerer/scry.toml` and
    /// `.sorcerer/spellbook/model.toml` may be; `.sorcerer/state/ledger.jsonl`,
    /// `.sorcerer/notes/.env` and `.sorcerer/notes/../state/ledger.jsonl` (not resolved) may not.
    pub fn allows_relative(&self, rel: &Path) -> bool {
        !rel.as_os_str().is_empty()
            && !has_a_dot_dot(rel)
            && !self.globs.is_match(rel)
            && (is_env_template(rel) || !self.env_files.is_match(rel))
    }

    /// The fence patterns as text: `claude`'s deny rules, and what tells one walk's fences from
    /// another's.
    pub fn patterns(&self) -> Vec<String> {
        self.patterns.clone()
    }

    /// The fences as a model is told them.
    ///
    /// Example: `**/.env*, .sorcerer/state, .sorcerer/state/**, .git/**`.
    pub fn described(&self) -> String {
        self.patterns.join(", ")
    }

    /// The project root the fences are relative to.
    pub fn root(&self) -> &Path {
        &self.root
    }
}

/// Whether a path that should be resolved still holds a `..`: it cannot be judged, so it is
/// fenced.
fn has_a_dot_dot(rel: &Path) -> bool {
    rel.components()
        .any(|component| component == Component::ParentDir)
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

/// Whether a path from the root is in sorcerer's own folder, `.sorcerer/`, its first name
/// compared ignoring case (to refuse more, never less). A model reads there like anywhere, but
/// a tool writes there only its own files (spellbook's records, the lackey's notes, the state),
/// never what a model wrote.
///
/// Example: `.sorcerer/config.toml` and `.Sorcerer/spellbook/x` are; `src/.sorcerer.rs` is not.
pub fn is_in_sorcerer_dir(rel: &Path) -> bool {
    rel.components().next().is_some_and(|first| {
        first
            .as_os_str()
            .to_str()
            .is_some_and(|name| name.eq_ignore_ascii_case(".sorcerer"))
    })
}

/// Whether a resolved path, relative to the root, is the notes directory or inside it (the
/// lackey writes its notes only there). Names are compared exactly, so on a case-sensitive file
/// system `.sorcerer/Notes/` is not the notes (on macOS and Windows a resolved path carries each
/// existing name as it is on disk). A path with `.` or `..` in it never is (the path must be
/// resolved first).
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
