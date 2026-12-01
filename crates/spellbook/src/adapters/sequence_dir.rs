//! Sequences on disk: each `.toml` file under `.sorcerer/spellbook/sequences/`, read against the
//! project's generators as they load from `.sorcerer/spellbook/generators/`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sorcerer_core::domain::project::Project;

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
