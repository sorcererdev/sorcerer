//! The files spellbook owns: written whole by a generator's owned create, listed in
//! `.sorcerer/spellbook/owned.toml` with the generator and the inputs they were made with, and
//! written again by `spellbook sync` whenever the template would now give something else. Each
//! starts with a line saying so, in its language's comment marks.
//!
//! ```toml
//! ["src/features/workouts/adapters/workout_rows.rs"]
//! generator = "persistence"
//! inputs    = { root = "Workout", tables = "Workout.entries.sets.weight=table" }
//! ```

use std::collections::BTreeMap;
use std::path::{Component, Path};

use sorcerer_core::domain::generated_regions::OWNED_OPENS;
use sorcerer_core::domain::language::CommentMarks;
use toml::{Table, Value};

use crate::domain::generator::{EditBody, GENERATORS_DIR};

/// Where the list of owned files is, from the project's root.
pub const OWNED_FILES: &str = ".sorcerer/spellbook/owned.toml";

/// The comment `owned.toml` starts with, written every time spellbook writes the file.
const OWNED_FILES_COMMENT: &str = "\
# The files spellbook owns. `spellbook sync` (and a save in the editor) writes each again, whole,
# from its generator's template and these inputs. Commit this file. To take a file back, remove
# its entry and the file's first line.
";

/// One owned file: its path from the project's root, the generator whose owned create writes
/// it, and the inputs it was made with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedEntry {
    pub path: String,
    pub generator: String,
    pub inputs: BTreeMap<String, String>,
}

/// Every owned file of a project, by path.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnedFiles {
    by_path: BTreeMap<String, OwnedEntry>,
}

impl OwnedFiles {
    /// Reads `owned.toml` strictly: each table is a path, with `generator` (text) and `inputs`
    /// (a table of texts, which may be left out when there are none); any other key is refused.
    ///
    /// Example: `["a.rs"]` with `generator = "stow"` and `colour = "red"` is refused with
    /// `.sorcerer/spellbook/owned.toml: ["a.rs"]: `colour` is not a key (write generator and
    /// inputs)`.
    pub fn read(text: &str) -> Result<OwnedFiles, String> {
        let table: Table = toml::from_str(text).map_err(|e| in_file(e.message()))?;
        let by_path = table
            .iter()
            .map(|(path, value)| Ok((path.clone(), entry_of(path, value)?)))
            .collect::<Result<_, String>>()?;
        Ok(OwnedFiles { by_path })
    }

    /// The entry of the file at this path, if spellbook owns it.
    pub fn entry_at(&self, path: &str) -> Option<&OwnedEntry> {
        self.by_path.get(path)
    }

    /// Every entry, by path.
    pub fn entries(&self) -> impl Iterator<Item = &OwnedEntry> {
        self.by_path.values()
    }

    /// These entries with this one in place of any at its path.
    pub fn with_entry(self, entry: OwnedEntry) -> OwnedFiles {
        let mut by_path = self.by_path;
        by_path.insert(entry.path.clone(), entry);
        OwnedFiles { by_path }
    }

    /// The file's text: the comment saying what it is, then a table per path, in path order.
    ///
    /// Example: one entry gives the comment, a blank line, and
    /// `["stow/workouts/workout.rs"]`, `generator = "stow"`, `inputs    = { root = "Workout" }`.
    pub fn text(&self) -> String {
        let tables: Vec<String> = self.by_path.values().map(entry_text).collect();
        format!("{OWNED_FILES_COMMENT}\n{}", tables.join("\n"))
    }
}

/// One entry as `owned.toml` writes it.
fn entry_text(entry: &OwnedEntry) -> String {
    let inputs: Vec<String> = entry
        .inputs
        .iter()
        .map(|(name, value)| format!("{} = {}", key_text(name), quoted(value)))
        .collect();
    let inputs = match inputs.is_empty() {
        true => "{}".to_string(),
        false => format!("{{ {} }}", inputs.join(", ")),
    };
    format!(
        "[{}]\ngenerator = {}\ninputs    = {inputs}\n",
        quoted(&entry.path),
        quoted(&entry.generator),
    )
}

/// A key bare when TOML allows it, else quoted.
fn key_text(key: &str) -> String {
    let bare = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    match bare {
        true => key.to_string(),
        false => quoted(key),
    }
}

fn quoted(text: &str) -> String {
    Value::String(text.to_string()).to_string()
}

/// One table of `owned.toml` read.
fn entry_of(path: &str, value: &Value) -> Result<OwnedEntry, String> {
    let at = |why: &str| in_file(&format!("[{}]: {why}", quoted(path)));
    let table = value
        .as_table()
        .ok_or_else(|| at("must be a table, with generator and inputs"))?;
    if let Some(key) = table
        .keys()
        .find(|key| !["generator", "inputs"].contains(&key.as_str()))
    {
        return Err(at(&format!(
            "`{key}` is not a key (write generator and inputs)"
        )));
    }
    let generator = match table.get("generator") {
        Some(Value::String(name)) => name.clone(),
        Some(_) => return Err(at("generator must be text")),
        None => return Err(at("generator is missing")),
    };
    let inputs = match table.get("inputs") {
        None => BTreeMap::new(),
        Some(Value::Table(inputs)) => inputs
            .iter()
            .map(|(name, value)| match value {
                Value::String(text) => Ok((name.clone(), text.clone())),
                _ => Err(at(&format!("inputs: {name} must be text"))),
            })
            .collect::<Result<_, String>>()?,
        Some(_) => return Err(at("inputs must be a table, { name = \"value\" }")),
    };
    Ok(OwnedEntry {
        path: path.to_string(),
        generator,
        inputs,
    })
}

fn in_file(why: &str) -> String {
    format!("{OWNED_FILES}: {why}")
}

/// The first line of a file spellbook owns, in its language's comment marks: who writes it, that
/// an edit is lost, and where what it is made from lives.
///
/// Example: for the generator `persistence` and its template `rows.rs.dt`, with `//`:
/// `// spellbook:owned by persistence. Edits are lost: spellbook sync writes this file again
/// (template .sorcerer/spellbook/generators/persistence/templates/rows.rs.dt, inputs in
/// .sorcerer/spellbook/owned.toml).`
pub fn header_line(generator: &str, body: &EditBody, comment: &CommentMarks) -> String {
    let folder = format!("{GENERATORS_DIR}/{generator}");
    let made_from = match body {
        EditBody::Template(name) => format!("template {folder}/templates/{name}"),
        EditBody::Text(_) | EditBody::Copy(_) => format!("its text in {folder}/generator.toml"),
    };
    comment.around(&format!(
        "{OWNED_OPENS} by {generator}. Edits are lost: spellbook sync writes this file again \
         ({made_from}, inputs in {OWNED_FILES})."
    ))
}

/// The file's text with its owned line on top.
pub fn with_header(header: &str, text: &str) -> String {
    format!("{header}\n{text}")
}

/// Whether a text's first line is a comment saying spellbook owns the file. Sync writes a
/// listed file again only while it holds this line, so a person who takes a file back by
/// deleting the line never has it overwritten.
///
/// Example: with `//`, `// spellbook:owned by stow. Edits are lost: …` is; a file whose first
/// line is `use crate::a::B;` is not.
pub fn has_owned_header(text: &str, comment: &CommentMarks) -> bool {
    text.lines()
        .next()
        .and_then(|first| comment.inside(first))
        .is_some_and(|inside| inside.starts_with(&format!("{OWNED_OPENS} by ")))
}

/// Whether a path from the project's root is `owned.toml` itself (spellbook writes it past the
/// fence on `.sorcerer/`, as it does a record).
pub fn is_owned_files_path(path: &Path) -> bool {
    let parts: Vec<Component> = path.components().collect();
    let wanted: Vec<Component> = Path::new(OWNED_FILES).components().collect();
    parts == wanted
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, inputs: &[(&str, &str)]) -> OwnedEntry {
        OwnedEntry {
            path: path.into(),
            generator: "stow".into(),
            inputs: inputs
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
        }
    }

    #[test]
    fn the_text_reads_back_as_written() {
        let owned = OwnedFiles::default()
            .with_entry(entry("b/two.x", &[]))
            .with_entry(entry(
                "a/one.x",
                &[("root", "Workout"), ("odd key", "a \"b\"")],
            ));
        let text = owned.text();
        assert!(text.starts_with("# The files spellbook owns."), "{text}");
        assert!(
            text.contains(
                "[\"a/one.x\"]\ngenerator = \"stow\"\ninputs    = { \"odd key\" = 'a \"b\"', root = \"Workout\" }\n"
            ),
            "{text}"
        );
        assert_eq!(OwnedFiles::read(&text), Ok(owned));
    }

    #[test]
    fn an_unknown_key_is_refused() {
        let read = OwnedFiles::read("[\"a.x\"]\ngenerator = \"stow\"\ncolour = \"red\"\n");
        assert_eq!(
            read,
            Err(".sorcerer/spellbook/owned.toml: [\"a.x\"]: `colour` is not a key (write generator and inputs)".into())
        );
        assert!(OwnedFiles::read("[\"a.x\"]\ninputs = {}\n").is_err());
    }

    #[test]
    fn the_header_is_one_comment_line_and_is_found_again() {
        let line = header_line(
            "stow",
            &EditBody::Template("stow.x.dt".into()),
            &CommentMarks::line("#"),
        );
        assert_eq!(
            line,
            "# spellbook:owned by stow. Edits are lost: spellbook sync writes this file again (template .sorcerer/spellbook/generators/stow/templates/stow.x.dt, inputs in .sorcerer/spellbook/owned.toml)."
        );
        let text = with_header(&line, "a = 1\n");
        assert!(has_owned_header(&text, &CommentMarks::line("#")));
        assert!(!has_owned_header("a = 1\n", &CommentMarks::line("#")));
        assert!(!has_owned_header(
            "# spellbook:owned\n",
            &CommentMarks::line("#")
        ));
    }

    #[test]
    fn only_owned_toml_is_the_owned_list() {
        assert!(is_owned_files_path(Path::new(
            ".sorcerer/spellbook/owned.toml"
        )));
        assert!(!is_owned_files_path(Path::new(
            ".sorcerer/spellbook/x/owned.toml"
        )));
        assert!(!is_owned_files_path(Path::new("owned.toml")));
    }
}
