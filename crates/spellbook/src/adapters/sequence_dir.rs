//! Sequences on disk: each `.toml` file under `.sorcerer/spellbook/sequences/`, read against the
//! project's generators as they load from `.sorcerer/spellbook/generators/`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sorcerer_core::domain::project::Project;
use sorcerer_core::domain::trust::TrustReason;

use crate::adapters::generator_dir::generators_in;
use crate::domain::generator::Generator;
use crate::domain::generator_problems::GeneratorProblem;
use crate::domain::sequence::{SEQUENCES_DIR, Sequence, SequenceProblem};
use crate::ports::sequences::Sequences;

/// The sequences of one project.
pub struct SequenceDirs {
    project: Arc<Project>,
}

impl SequenceDirs {
    pub fn new(project: Arc<Project>) -> SequenceDirs {
        SequenceDirs { project }
    }
}

impl Sequences for SequenceDirs {
    fn all(&self) -> Vec<Result<Sequence, SequenceProblem>> {
        let files = sequence_files(&self.project.root);
        if files.is_empty() {
            return Vec::new();
        }
        let generators = generators_in(&self.project);
        files
            .iter()
            .map(|(id, path)| load_sequence(id, path, &generators))
            .collect()
    }

    fn named(&self, id: &str) -> Option<Result<Sequence, SequenceProblem>> {
        sequence_files(&self.project.root)
            .into_iter()
            .find(|(found, _)| found == id)
            .map(|(id, path)| load_sequence(&id, &path, &generators_in(&self.project)))
    }
}

/// Each sequence file's id (its name without `.toml`) and path, by id.
fn sequence_files(root: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(root.join(SEQUENCES_DIR)) else {
        return Vec::new();
    };
    let mut files: Vec<(String, PathBuf)> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_file())
        .filter_map(|path| {
            let id = path
                .file_name()?
                .to_str()?
                .strip_suffix(".toml")?
                .to_string();
            Some((id, path))
        })
        .collect();
    files.sort();
    files
}

fn load_sequence(
    id: &str,
    path: &Path,
    generators: &[Result<Generator, GeneratorProblem>],
) -> Result<Sequence, SequenceProblem> {
    let problem = |why: String| SequenceProblem {
        sequence: id.to_string(),
        why,
    };
    let text = std::fs::read_to_string(path).map_err(|e| problem(e.to_string()))?;
    Sequence::read(id, &text, generators).map_err(problem)
}

/// Each step's `check` in the project's sequences, as a setting that needs trust: the editor's
/// server runs one only in a project on the user's trust list. The files are read loosely (any
/// `[[steps]]` with a `check` array counts, even in a sequence that does not load), so a broken
/// sequence never hides a command.
///
/// Example: `aggregate.toml`'s second step gives the key
/// `.sorcerer/spellbook/sequences/aggregate.toml [[steps]] 2 (Persistence) check` and the value
/// `make test-{= root_feature =}`.
pub fn sequence_trust_reasons(root: &Path) -> Vec<TrustReason> {
    sequence_files(root)
        .into_iter()
        .flat_map(|(id, path)| {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            checks_in(&id, &text)
        })
        .collect()
}

/// The `check` arrays of a sequence file's steps, as reasons.
fn checks_in(id: &str, text: &str) -> Vec<TrustReason> {
    let Ok(file) = text.parse::<toml::Table>() else {
        return Vec::new();
    };
    let steps = file
        .get("steps")
        .and_then(toml::Value::as_array)
        .cloned()
        .unwrap_or_default();
    steps
        .iter()
        .enumerate()
        .filter_map(|(index, step)| {
            let args: Vec<String> = step
                .get("check")?
                .as_array()?
                .iter()
                .map(|arg| arg.as_str().unwrap_or_default().to_string())
                .collect();
            let name = step
                .get("name")
                .and_then(toml::Value::as_str)
                .unwrap_or_default();
            Some(TrustReason {
                key: format!(
                    "{SEQUENCES_DIR}/{id}.toml [[steps]] {} ({name}) check",
                    index + 1
                ),
                value: args.join(" "),
            })
        })
        .collect()
}
