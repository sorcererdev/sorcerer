//! The pack's model conventions, `.sorcerer/spellbook/model.toml`: where aggregates live and how
//! a type's name says what it is. About ten lines, each a convention rather than an interface:
//!
//! ```toml
//! roots     = "src/features/{feature}/domain/*.rs"   # where aggregates live, one per file
//! exclude   = ["src/features/accounts/**", "**/mod.rs"]
//! id        = "{= name =}Id"        # a root has a field of its own id type
//! reference = "{= target =}Id"      # an id of a type defined in another file
//! owner     = "UserId"              # a root with a field of this type is one person's
//! kinds     = { table = "kinds", type = "rust", also = "accepts" }
//! rebuild   = "from_parts"          # the function generated code rebuilds a type with
//! stored    = "src/features/{= feature =}/ports/{= name|snake =}_repo.rs"
//! ```

use toml::{Table, Value};

use crate::domain::generator_problems::unknown_key_text;
use crate::domain::path_pattern::PathPattern;
use crate::domain::tables::{TABLES_FILE, Tables};

/// The file's name, as errors name it, beside `tables.toml`.
pub const MODEL_FILE: &str = "model.toml";

/// The keys `model.toml` takes.
const MODEL_KEYS: &[&str] = &[
    "roots",
    "exclude",
    "id",
    "reference",
    "owner",
    "kinds",
    "rebuild",
    "stored",
];

/// The keys of `kinds = { … }`.
const KINDS_KEYS: &[&str] = &["table", "type", "also"];

/// The slot `roots` names the feature folder with.
pub const FEATURE_SLOT: &str = "feature";

/// `model.toml`, read and checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelConventions {
    /// Where aggregates live: a path pattern whose `{feature}` slot is the feature's folder.
    pub roots: PathPattern,
    /// Paths `roots` matches that hold no aggregate.
    pub exclude: Vec<PathPattern>,
    /// A root's own id type, from its name (`{= name =}Id`).
    pub id: Convention,
    /// The id type of another root, from that root's name (`{= target =}Id`).
    pub reference: Convention,
    /// The type a root holds when it is one person's (`UserId`); `None` when every root is shared.
    pub owner: Option<String>,
    pub kinds: KindColumns,
    /// The function each type rebuilds itself with from stored values; `None` when not checked.
    pub rebuild: Option<String>,
    /// Where a root's repository is, as a template over `feature` and `name`; `None` when no
    /// reference is ever stored.
    pub stored: Option<String>,
}

/// Which table holds the kinds, and the columns a type is matched against.
///
/// Example: `{ table = "kinds", type = "rust", also = "accepts" }` matches `u32` to the row whose
/// `accepts` cell lists `u32`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindColumns {
    pub table: String,
    /// The column holding a kind's type as written in code.
    pub type_column: String,
    /// The column holding other types the kind accepts, separated by spaces.
    pub also_column: Option<String>,
}

/// A one-slot template read both ways: forwards to write a type's name, backwards to tell
/// whether a type follows the convention and what fills its slot.
///
/// Example: `{= target =}Id` writes `ExerciseId` for `Exercise`, and matches `ExerciseId`,
/// giving `Exercise`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Convention {
    before: String,
    after: String,
}

impl Convention {
    /// Reads a template with exactly one `{= slot =}` and no filter.
    ///
    /// Example: `{= name =}Id` is the convention with nothing before the slot and `Id` after it;
    /// `{= name =}{= x =}` is refused.
    pub fn parse(key: &str, text: &str) -> Result<Convention, String> {
        let one_slot =
            || format!("{key} = \"{text}\": write one `{{= name =}}` and the text around it");
        let (before, rest) = text.split_once("{=").ok_or_else(one_slot)?;
        let (slot, after) = rest.split_once("=}").ok_or_else(one_slot)?;
        let plain_slot = !slot.trim().is_empty() && !slot.contains('|');
        if !plain_slot || after.contains("{=") || before.contains("=}") {
            return Err(one_slot());
        }
        Ok(Convention {
            before: before.to_string(),
            after: after.to_string(),
        })
    }

    /// What fills the slot when the type's name follows the convention; `None` otherwise, or
    /// when the slot would be empty.
    ///
    /// Example: for `{= target =}Id`, `ExerciseId` gives `Exercise` and `Id` gives `None`.
    pub fn matched(&self, type_core: &str) -> Option<String> {
        let inner = type_core
            .strip_prefix(&self.before)?
            .strip_suffix(&self.after)?;
        (!inner.is_empty()).then(|| inner.to_string())
    }

    /// The type's name for a name in the slot.
    ///
    /// Example: for `{= name =}Id`, `Workout` gives `WorkoutId`.
    pub fn written(&self, name: &str) -> String {
        format!("{}{name}{}", self.before, self.after)
    }
}

/// Reads `model.toml`, refusing a key it does not take with the nearest one it does.
///
/// Example: `rots = "src/*.rs"` is refused with "`rots` is not a key; did you mean `roots`?".
pub fn read_model_conventions(text: &str) -> Result<ModelConventions, String> {
    let table: Table = toml::from_str(text).map_err(|e| e.message().to_string())?;
    refuse_unknown(&table, MODEL_KEYS, "")?;
    let roots = PathPattern::parse(&required_text(&table, "roots")?)?;
    if !roots.slots().iter().any(|slot| slot == FEATURE_SLOT) {
        return Err(format!(
            "roots = \"{}\": name the feature's folder with `{{{FEATURE_SLOT}}}`",
            roots.text()
        ));
    }
    Ok(ModelConventions {
        roots,
        exclude: texts(&table, "exclude")?
            .iter()
            .map(|pattern| PathPattern::parse(pattern))
            .collect::<Result<_, _>>()?,
        id: Convention::parse("id", &required_text(&table, "id")?)?,
        reference: Convention::parse("reference", &required_text(&table, "reference")?)?,
        owner: optional_text(&table, "owner")?,
        kinds: kind_columns(&table)?,
        rebuild: optional_text(&table, "rebuild")?,
        stored: optional_text(&table, "stored")?,
    })
}

impl ModelConventions {
    /// Checks the conventions against the lookup tables: the kinds table must be there.
    pub fn check_against(&self, tables: &Tables) -> Result<(), String> {
        match tables.rows(&self.kinds.table) {
            Some(_) => Ok(()),
            None => Err(format!(
                "kinds names the table `{}`, which {TABLES_FILE} does not have",
                self.kinds.table
            )),
        }
    }
}

fn kind_columns(table: &Table) -> Result<KindColumns, String> {
    let Some(Value::Table(kinds)) = table.get("kinds") else {
        return Err(
            "kinds is missing: write kinds = { table = \"kinds\", type = \"<column>\" }".into(),
        );
    };
    refuse_unknown(kinds, KINDS_KEYS, "kinds: ")?;
    Ok(KindColumns {
        table: required_text(kinds, "table")?,
        type_column: required_text(kinds, "type")?,
        also_column: optional_text(kinds, "also")?,
    })
}

fn refuse_unknown(table: &Table, known: &[&str], place: &str) -> Result<(), String> {
    match table.keys().find(|key| !known.contains(&key.as_str())) {
        Some(key) => Err(format!("{place}{}", unknown_key_text(key, known))),
        None => Ok(()),
    }
}

fn required_text(table: &Table, key: &str) -> Result<String, String> {
    optional_text(table, key)?.ok_or_else(|| format!("{key} is missing"))
}

fn optional_text(table: &Table, key: &str) -> Result<Option<String>, String> {
    match table.get(key) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("{key}: a value is text")),
    }
}

fn texts(table: &Table, key: &str) -> Result<Vec<String>, String> {
    match table.get(key) {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| format!("{key}: each item is text"))
            })
            .collect(),
        Some(_) => Err(format!("{key}: a value is a list of text")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_convention_reads_both_ways() {
        let reference = Convention::parse("reference", "{= target =}Id").unwrap();
        assert_eq!(reference.written("Exercise"), "ExerciseId");
        assert_eq!(reference.matched("ExerciseId"), Some("Exercise".into()));
        assert_eq!(reference.matched("Id"), None);
        assert_eq!(reference.matched("Exercise"), None);
        assert!(Convention::parse("id", "{= a =}{= b =}").is_err());
        assert!(Convention::parse("id", "{= a|pascal =}Id").is_err());
        assert!(Convention::parse("id", "Id").is_err());
    }

    #[test]
    fn roots_must_name_the_feature() {
        let why = read_model_conventions(
            "roots = \"src/*.rs\"\nid = \"{= name =}Id\"\nreference = \"{= target =}Id\"\nkinds = { table = \"kinds\", type = \"code\" }\n",
        )
        .unwrap_err();
        assert_eq!(
            why,
            "roots = \"src/*.rs\": name the feature's folder with `{feature}`"
        );
    }

    #[test]
    fn an_unknown_kinds_key_is_named() {
        let why = read_model_conventions(
            "roots = \"src/{feature}/*.rs\"\nid = \"{= name =}Id\"\nreference = \"{= target =}Id\"\nkinds = { table = \"kinds\", typ = \"code\" }\n",
        )
        .unwrap_err();
        assert_eq!(why, "kinds: `typ` is not a key; did you mean `type`?");
    }
}
