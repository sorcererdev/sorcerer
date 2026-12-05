//! Sequences on disk: each `.toml` file under `.sorcerer/spellbook/sequences/`, read against the
//! project's generators as they load from `.sorcerer/spellbook/generators/`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sha2::{Digest, Sha256};
use sorcerer_core::adapters::trust_list::TrustList;
use sorcerer_core::domain::project::Project;

use crate::adapters::generator_dir::generators_in;
use crate::domain::generator::Generator;
use crate::domain::generator_problems::GeneratorProblem;
use crate::domain::sequence::{SEQUENCES_DIR, Sequence, SequenceProblem};
use crate::domain::step_status::Trusted;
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

/// A step's `check` the user is asked to trust: where it is and what it runs.
///
/// Example: the second step of `.sorcerer/spellbook/sequences/aggregate.toml`, named
/// "Persistence", is `file` that path, `step` 2, `title` "Persistence", and `command` the
/// check's arguments joined, such as `make test-{= root_feature =}` (a template part stays as
/// written).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckToTrust {
    pub file: String,
    pub step: usize,
    /// The step's name; empty when it has none.
    pub title: String,
    pub command: String,
}

/// Each step's `check` in the project's sequences: the editor's server runs one only in a
/// project on the user's trust list, trusted with these very commands. The files are read
/// loosely (any `[[steps]]` with a `check` array counts, even in a sequence that does not
/// load), so a broken sequence never hides a command.
pub fn sequence_trust_reasons(root: &Path) -> Vec<CheckToTrust> {
    checks_declared(root)
        .into_iter()
        .map(|declared| CheckToTrust {
            command: shown_command(&declared.args),
            file: declared.file,
            step: declared.step,
            title: declared.title,
        })
        .collect()
}

/// Whether the editor's server may run this project's checks: the root is on the user's list,
/// trusted with the check commands the sequences hold now. A `git pull` or an `init --update`
/// that changes a command makes it `No` until `spellbook trust` again.
pub fn checks_trusted(list: Option<&TrustList>, root: &Path) -> Trusted {
    let digest = checks_digest(root);
    match list.is_some_and(|list| list.commands_trusted(root, &digest)) {
        true => Trusted::Yes,
        false => Trusted::No,
    }
}

/// Trusts the project's root with the check commands its sequences hold now.
pub fn trust_checks(list: &TrustList, root: &Path) -> sorcerer_core::Result<()> {
    list.trust_commands(root, &checks_digest(root))
}

/// A command as `spellbook trust` lists it: each argument as written, but one holding a space,
/// a quote or a control character (a line break, a terminal escape) quoted with its escapes
/// shown, so no argument can hide or forge a line of the listing.
///
/// Example: `["make", "a b", "x\ny"]` is `make "a b" "x\ny"`.
fn shown_command(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            let outside_slots = template_slots().replace_all(arg, "");
            let plain = !arg.is_empty()
                && !arg.chars().any(|c| c.is_control() || c == '"' || c == '\'')
                && !outside_slots.chars().any(char::is_whitespace);
            match plain {
                true => arg.clone(),
                false => format!("{arg:?}"),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A template's slots (`{= ids =}`): their spaces are the template's, not an argument split.
fn template_slots() -> regex::Regex {
    regex::Regex::new(r"\{=[^=]*=\}").expect("a fixed pattern")
}

/// A language's `[test]` command the user is asked to trust: the editor's server runs the
/// project's tests with it.
///
/// Example: `file` `.sorcerer/languages/rust/language.toml`, `key` `run_tests`, `command`
/// `cargo test --lib -- --exact {= ids =}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestCommandToTrust {
    pub file: String,
    pub key: String,
    pub command: String,
}

/// Each `[test]` command (`run_tests`, `run_file`, `run_all`) in the project's own language
/// files, by language name. Read loosely, as the checks are, so a file that does not load still
/// shows its commands.
pub fn test_command_trust_reasons(root: &Path) -> Vec<TestCommandToTrust> {
    test_commands_declared(root)
        .into_iter()
        .map(|declared| TestCommandToTrust {
            file: declared.file,
            key: declared.title,
            command: shown_command(&declared.args),
        })
        .collect()
}

/// The `[test]` commands of `.sorcerer/languages/*/language.toml`, as declared checks (their
/// title the key's name), so the trust digest covers them like a step's check.
fn test_commands_declared(root: &Path) -> Vec<DeclaredCheck> {
    let Ok(entries) = std::fs::read_dir(root.join(".sorcerer/languages")) else {
        return Vec::new();
    };
    // Listed exactly as the loader lists the layers (`grammar.rs::project_layers`), so no
    // language it loads (a folder whose name is not UTF-8 among them) is missing here.
    let mut folders: Vec<(String, PathBuf)> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_dir())
        .map(|entry| {
            (
                entry.file_name().to_string_lossy().into_owned(),
                entry.path(),
            )
        })
        .collect();
    folders.sort();
    folders
        .into_iter()
        .flat_map(|(name, folder)| {
            let file = format!(".sorcerer/languages/{name}/language.toml");
            let text = std::fs::read_to_string(folder.join("language.toml")).unwrap_or_default();
            test_commands_in(&file, &text)
        })
        .collect()
}

fn test_commands_in(file: &str, text: &str) -> Vec<DeclaredCheck> {
    let Ok(table) = text.parse::<toml::Table>() else {
        return Vec::new();
    };
    let Some(test) = table.get("test").and_then(toml::Value::as_table) else {
        return Vec::new();
    };
    ["run_tests", "run_file", "run_all"]
        .into_iter()
        .filter_map(|key| {
            let args = test.get(key)?.as_array()?;
            Some(DeclaredCheck {
                key: format!("{file} [test] {key}"),
                file: file.to_string(),
                step: 0,
                title: key.to_string(),
                args: args
                    .iter()
                    .map(|arg| arg.as_str().unwrap_or_default().to_string())
                    .collect(),
            })
        })
        .collect()
}

/// One SHA-256 over every check's key and arguments, each with its length first, so a changed,
/// added or removed argument changes it; then the same over each `[test]` command, so the
/// editor runs tests only with the commands trusted. A project with no `[test]` command keeps
/// the digest it had.
fn checks_digest(root: &Path) -> String {
    let digest = checks_declared(root)
        .iter()
        .chain(test_commands_declared(root).iter())
        .flat_map(|declared| std::iter::once(&declared.key).chain(&declared.args))
        .fold(Sha256::new(), |hasher, part| {
            hasher
                .chain_update((part.len() as u64).to_le_bytes())
                .chain_update(part.as_bytes())
        })
        .finalize();
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("sha256:{hex}")
}

/// A step's `check` as its file has it: where it is, and its arguments unfilled. The `key`
/// is what the digest hashes; it stays as it is so that projects already trusted stay trusted.
struct DeclaredCheck {
    key: String,
    file: String,
    step: usize,
    title: String,
    args: Vec<String>,
}

fn checks_declared(root: &Path) -> Vec<DeclaredCheck> {
    sequence_files(root)
        .into_iter()
        .flat_map(|(id, path)| {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            checks_in(&id, &text)
        })
        .collect()
}

/// The `check` arrays of a sequence file's steps.
fn checks_in(id: &str, text: &str) -> Vec<DeclaredCheck> {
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
            Some(DeclaredCheck {
                key: format!(
                    "{SEQUENCES_DIR}/{id}.toml [[steps]] {} ({name}) check",
                    index + 1
                ),
                file: format!("{SEQUENCES_DIR}/{id}.toml"),
                step: index + 1,
                title: name.to_string(),
                args,
            })
        })
        .collect()
}
