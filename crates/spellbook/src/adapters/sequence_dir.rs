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

/// Whether the editor's server may run this project's checks and tests: the root is on the
/// user's list, trusted with the check commands the sequences hold now and the `[test]` (and
/// project `[imports]`) tables of the project as loaded. The tables are read from `project`,
/// the very value a test command is then built from, never from a second read of the disk. A
/// `git pull` or an `init --update` that changes any of it makes it `No` until `spellbook
/// trust` again.
pub fn checks_trusted(list: Option<&TrustList>, project: &Project) -> Trusted {
    let digest = checks_digest(project);
    match list.is_some_and(|list| list.commands_trusted(&project.root, &digest)) {
        true => Trusted::Yes,
        false => Trusted::No,
    }
}

/// Trusts the project's root with the check commands its sequences hold now and its test
/// settings as loaded.
pub fn trust_checks(list: &TrustList, project: &Project) -> sorcerer_core::Result<()> {
    list.trust_commands(&project.root, &checks_digest(project))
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
            // Only printable ASCII and letters or digits are shown bare: a control character,
            // a bidirectional override or a zero-width space could make the line read
            // otherwise than it runs.
            let plain = !arg.is_empty()
                && arg.chars().all(|c| {
                    (c.is_ascii_graphic() || c == ' ' || c.is_alphanumeric())
                        && c != '"'
                        && c != '\\'
                        && c != '\''
                })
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

/// One test setting the user is asked to trust: a key of a language's `[test]` table, or of
/// its `[imports]` table when the project sets it (it names the test ids' module slots). Every
/// key is covered, since each changes what a run runs, where, or what it reads or removes
/// (`report`, `root`, `tests_for`, `file_id`, …).
///
/// Example: `file` `.sorcerer/languages/lang/language.toml`, `key` `[test] run_tests`, `value`
/// `runner --exact {= ids =}`; `key` `[test] lines.passed`, `value` `"^ok (.+)$"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestSettingToTrust {
    pub file: String,
    pub key: String,
    pub value: String,
}

/// Each test setting of the project's own language layers, by language name, from the loaded
/// project (the same tables a run is built from).
pub fn test_setting_trust_reasons(project: &Project) -> Vec<TestSettingToTrust> {
    test_settings_declared(project)
        .into_iter()
        .map(|declared| TestSettingToTrust {
            file: declared.file,
            key: declared.title,
            value: shown_command(&declared.args),
        })
        .collect()
}

/// The tables trust covers: `[test]` always, `[imports]` when the project's layer sets it (a
/// shipped one changes only with sorcerer itself).
const TRUSTED_TABLES: [&str; 2] = ["test", "imports"];

/// Every key of each project-layer `[test]` (and `[imports]`) as a declared check: its key the
/// file and the dotted key, its arguments the value's strings. A project with no `[test]`
/// declares nothing, so its digest is the one it had.
fn test_settings_declared(project: &Project) -> Vec<DeclaredCheck> {
    let languages = &project.languages;
    languages
        .names()
        .into_iter()
        .filter_map(|name| languages.get(name))
        .filter(|language| language.rest.contains_key("test"))
        .flat_map(|language| {
            let file = format!(".sorcerer/languages/{}/language.toml", language.name);
            TRUSTED_TABLES
                .into_iter()
                .filter(|table| language.origins.get(*table).map(String::as_str) == Some("project"))
                .filter_map(|table| Some((table, language.rest.get(table)?)))
                .flat_map(|(table, value)| settings_of(&file, &format!("[{table}]"), "", value))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// A table's keys, nested tables as dotted keys, each value as its strings.
fn settings_of(file: &str, table: &str, prefix: &str, value: &toml::Value) -> Vec<DeclaredCheck> {
    match value {
        toml::Value::Table(keys) => keys
            .iter()
            .flat_map(|(key, value)| {
                let dotted = match prefix {
                    "" => key.clone(),
                    _ => format!("{prefix}.{key}"),
                };
                settings_of(file, table, &dotted, value)
            })
            .collect(),
        leaf => vec![DeclaredCheck {
            key: format!("{file} {table} {prefix}"),
            file: file.to_string(),
            step: 0,
            title: format!("{table} {prefix}"),
            args: strings_of(leaf),
        }],
    }
}

/// A value as the strings the digest hashes and the listing shows.
fn strings_of(value: &toml::Value) -> Vec<String> {
    match value {
        toml::Value::String(text) => vec![text.clone()],
        toml::Value::Array(items) => items.iter().flat_map(strings_of).collect(),
        other => vec![other.to_string()],
    }
}

/// One SHA-256 over the trust document (`trust_document`): every step check and every test
/// setting, each a key with its whole argument list. A changed, added, removed or moved argument
/// changes it, so the editor runs only what was trusted.
fn checks_digest(project: &Project) -> String {
    let document = trust_document(
        &checks_declared(&project.root),
        &test_settings_declared(project),
    );
    let digest = Sha256::digest(document.as_bytes());
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("sha256:{hex}")
}

/// The trust document's version, in it: a project trusted under an earlier form of the digest
/// (before 0.16.1, a run of length-prefixed words in which an argument could read as the next
/// check's key) is asked to trust once more.
const TRUST_DOCUMENT_VERSION: u32 = 2;

/// What is trusted, as one unambiguous JSON document: `{"version": 2, "checks": [[key,
/// [arguments…]], …], "test": [[key, [arguments…]], …]}`, in the order they are declared. Every
/// string is quoted and escaped and every list closed, so no argument can read as the next key
/// and two different sets of commands and settings never give the same text.
///
/// Example: `run_all = ["a", "b"]` and `run_all = ["a"]`, `run_file = ["b"]` give two different
/// documents, as do a check `["make", "x"]` and a check `["make"]` followed by one named `x`.
fn trust_document(checks: &[DeclaredCheck], settings: &[DeclaredCheck]) -> String {
    let pairs = |declared: &[DeclaredCheck]| -> Vec<(String, Vec<String>)> {
        declared
            .iter()
            .map(|one| (one.key.clone(), one.args.clone()))
            .collect()
    };
    serde_json::json!({
        "version": TRUST_DOCUMENT_VERSION,
        "checks": pairs(checks),
        "test": pairs(settings),
    })
    .to_string()
}

/// A step's `check` as its file has it: where it is, and its arguments unfilled. The `key` is
/// what the trust document names it by.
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
