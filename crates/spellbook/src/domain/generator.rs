//! A generator: what `generator.toml` says, read strictly. The keys are olifant's (the M1 ones);
//! a key that is not one gets a sentence saying what to write instead
//! ([`crate::domain::generator_problems`]). The checks that look across the file (inputs against
//! queries, holes against the language, templates against the names) are in
//! [`crate::domain::generator_checks`].
//!
//! ```toml
//! name     = "Command"
//! summary  = "A command of a service, with its test"
//! language = "toy"
//!
//! [inputs.command]
//! type   = "ident"
//! prompt = "The command, a verb phrase"
//!
//! [[edits]]
//! create   = "src/{= command|snake =}.toy"
//! template = "command.toy.dt"
//! ```

use std::collections::BTreeMap;

use regex::Regex;
use sorcerer_core::domain::name_forms::words_of;
use sorcerer_core::domain::templates::{Piece, pieces};
use toml::{Table, Value};

use crate::domain::generator_problems::{unknown_key_text, unknown_value_text};
use crate::domain::inputs::{PROJECT, TIMESTAMP};
use crate::domain::list_items::{AppliesWhen, ItemFlag, ItemPattern, OPTIONAL};
use crate::domain::model_conventions::ModelConventions;
use crate::domain::refusals::Refusal;
use crate::domain::tables::Tables;

/// Where a project keeps its generators, relative to its root.
pub const GENERATORS_DIR: &str = ".sorcerer/spellbook/generators";

/// One generator, its file read and checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Generator {
    /// The directory's name: what `spellbook new <id>` takes.
    pub id: String,
    pub name: String,
    pub summary: String,
    pub description: String,
    /// The language the generator is for (a project language), shown by `list` and `show`.
    pub language: String,
    pub examples: Vec<String>,
    /// The inputs in the file's order, which is the order they are asked in.
    pub inputs: Vec<(String, Input)>,
    pub queries: BTreeMap<String, Query>,
    /// The derived names in the file's order: each may use the inputs and the ones before it.
    pub derive: Vec<(String, String)>,
    pub edits: Vec<Edit>,
    /// The holes `[holes.X]` describes: filled from the inputs, or naming a guide for whoever
    /// fills them.
    pub holes: BTreeMap<String, HoleSource>,
    /// Files a filler may read (olifant's key), kept for later milestones.
    pub context: Vec<String>,
    /// Each template file's name (under `templates/`) and its text.
    pub templates: BTreeMap<String, String>,
    /// `[[uses]]`: other generators planned into the same plan after this one's edits.
    pub uses: Vec<Use>,
    /// Each file under `files/` (by its path there with `/`) and its bytes: what a `copy` edit
    /// writes unchanged.
    pub files: BTreeMap<String, Vec<u8>>,
    /// `[notes] after`: lines printed once the plan lands, each a template over the inputs and
    /// derived names (what to run next, a file to fill in).
    pub notes_after: Vec<String>,
    /// `[[refuse]]`: the shapes of its values the generator does not write, each with the
    /// sentence that says so; any that holds stops the plan before anything is written.
    pub refusals: Vec<Refusal>,
    /// The project's lookup tables (`tables.toml` beside the generators), which a template reads
    /// as `{= kinds[f.kind].rust =}` and a list input's `keys_of` checks items against.
    pub tables: Tables,
    /// The project's model conventions (`model.toml` beside the generators), when it has them:
    /// where aggregates live and how their types are read.
    pub model: Option<ModelConventions>,
}

impl Generator {
    /// Whether the generator declares an input of this name.
    ///
    /// Example: `shape` declares `model`, and not `modle` or the built-in `project`.
    pub fn has_input(&self, name: &str) -> bool {
        self.inputs.iter().any(|(input, _)| input == name)
    }

    /// Whether the generator reads the aggregates: a root input, or a list part that must name
    /// one (`must_exist = { query = "roots" }`) or suggests them (`suggest = ["query:roots"]`).
    /// Only such a generator needs `model.toml` to load.
    pub fn reads_roots(&self) -> bool {
        self.inputs.iter().any(|(_, input)| {
            let parts_read_roots = match &input.kind {
                InputKind::List { parts, .. } => parts.values().any(|hints| {
                    hints
                        .must_exist
                        .as_ref()
                        .is_some_and(|must| must.query == ROOTS)
                        || hints
                            .suggest
                            .contains(&Suggestion::Query(ROOTS.to_string()))
                }),
                _ => false,
            };
            input.is_root() || input.lays_out_tables() || parts_read_roots
        })
    }
}

impl Generator {
    /// The root input whose record keeps an input's value (`remember`): a picks input's `of`,
    /// else the last root input before it; `None` when there is none.
    ///
    /// Example: in a generator with `root` then `writes`, `writes` is kept in `root`'s record.
    pub fn root_input_of(&self, input: &str) -> Option<&str> {
        let at = self.inputs.iter().position(|(name, _)| name == input)?;
        if let InputKind::Picks { of, .. } = &self.inputs[at].1.kind {
            return Some(of);
        }
        self.inputs[..at]
            .iter()
            .rev()
            .find(|(_, earlier)| earlier.is_root())
            .map(|(name, _)| name.as_str())
    }
}

/// `[[uses]]`: another generator planned into the same plan, its inputs templates over this
/// generator's values.
///
/// Example: `{ generator = "port", with = { port = "{= port =}" } }` plans the `port` generator
/// with this generator's `port`. With `unless = { exists = "src/features/{= feature|snake =}" }`
/// and `first = true`, a `crud` plans the `feature` generator only when that folder is not there
/// yet, and before its own edits, so they may insert into the files it creates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Use {
    pub generator: String,
    pub with: BTreeMap<String, String>,
    /// A path, a template over this generator's values: the use is skipped when it exists on
    /// disk or an earlier edit of the plan creates it (a folder exists when a file under it does).
    pub unless_exists: Option<String>,
    /// Planned after the generator's own edits, or before them (`first = true`).
    pub order: UseOrder,
}

/// When a `[[uses]]` is planned: after the generator's own edits (the default), or before them
/// (`first = true`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UseOrder {
    AfterOwnEdits,
    BeforeOwnEdits,
}

/// One input a person gives (or the project gives, when an enum that takes no new name has one
/// choice).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    pub kind: InputKind,
    /// The one-string question of older generators; it stands in for `label` and `help` when
    /// they are not given.
    pub prompt: String,
    /// A short name the editors show beside the input (`Feature`).
    pub label: Option<String>,
    /// One plain sentence the editors show while the input is focused.
    pub help: Option<String>,
    pub optional: bool,
    /// What the input is when nobody gives it: a template over the built-ins (`project`,
    /// `timestamp`) and the inputs before it, such as `"{= model|plural =}"`.
    pub default: Option<String>,
    /// When the input is asked at all (`asked_when`); always when the key is absent.
    pub asked_when: AskedWhen,
    /// Whether the record of its root keeps the value (`remember = true`), so the next run
    /// starts from it.
    pub remember: Remember,
}

/// `asked_when = { root_shared = "true" }`: the input is asked only when each of a root's
/// one-line names has the value given. When it does not hold the form leaves the input out and
/// its value is empty.
///
/// Example: with `asked_when = { root_shared = "true" }`, `writes` is asked for `Exercise`
/// (shared) and not for `Workout` (one person's), where its value is `""`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AskedWhen(pub BTreeMap<String, String>);

/// Whether an input is asked, or left out with an empty value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    Yes,
    No,
}

impl AskedWhen {
    /// Whether the input is asked over these one-line values (a name not among them is empty).
    pub fn asked(&self, pairs: &[(&str, &str)]) -> Asked {
        let holds = self
            .0
            .iter()
            .all(|(name, wanted)| value_named(pairs, name) == wanted);
        match holds {
            true => Asked::Yes,
            false => Asked::No,
        }
    }
}

/// Whether a root's record keeps an input's value (`remember = true`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remember {
    Yes,
    No,
}

/// `when_input = { writes = ["any-signed-in", ""] }`: the edit is made only when each named
/// value is one of the ones listed (`""` is an input not asked). Always made when the key is
/// absent. A name is an input with choices, or a root's fact (`root_has_constructor`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WhenInput(pub BTreeMap<String, Vec<String>>);

impl WhenInput {
    /// Whether the edit is made over these one-line values.
    ///
    /// Example: `{ writes = ["any-signed-in", ""] }` holds when `writes` is `""` and not when
    /// it is `read-only`.
    pub fn holds(&self, pairs: &[(&str, &str)]) -> bool {
        self.0.iter().all(|(name, allowed)| {
            let value = value_named(pairs, name);
            allowed.iter().any(|one| one == value)
        })
    }
}

/// The value of a name among one-line values; empty when it is not there.
fn value_named<'p>(pairs: &[(&'p str, &'p str)], name: &str) -> &'p str {
    pairs
        .iter()
        .find(|(known, _)| *known == name)
        .map_or("", |(_, value)| value)
}

impl Input {
    /// The short name to show beside the input: its `label`, else its `prompt`.
    ///
    /// Example: an input with only `prompt = "The service it belongs to"` shows that sentence.
    pub fn label_text(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.prompt)
    }

    /// The sentence to show while the input is focused: its `help`, else its `prompt`.
    pub fn help_text(&self) -> &str {
        self.help.as_deref().unwrap_or(&self.prompt)
    }

    /// Whether the input is a root: an enum over spellbook's own query [`ROOTS`], whose value is
    /// an aggregate's name and whose template value is its model.
    ///
    /// Example: `[inputs.root] type = "enum"`, `one_of = "roots"`.
    pub fn is_root(&self) -> bool {
        matches!(&self.kind, InputKind::Enum { one_of, .. } if one_of == ROOTS)
    }

    /// Whether the input is a tables input, whose value is the changes to the tables laid out
    /// for the root input it names (`of`).
    pub fn lays_out_tables(&self) -> bool {
        matches!(self.kind, InputKind::Tables { .. })
    }

    /// Whether the input is tick boxes over a list of a root's model.
    pub fn is_picks(&self) -> bool {
        matches!(self.kind, InputKind::Picks { .. })
    }

    /// Whether a value is a new one rather than one of the choices: no choice has the same
    /// snake form, so `Workouts` and `workouts` are the same value. An empty value is not new.
    ///
    /// Example: with the choices `["accounts", "workouts"]`, `Workouts` is not new and
    /// `projects` is.
    pub fn is_new(&self, value: &str, choices: &[String]) -> bool {
        !value.is_empty() && !choices.iter().any(|choice| same_name(choice, value))
    }

    /// The inputs its default reads, in the order the default names them, each once; the
    /// built-ins are left out. An editor fills the default again when one of them changes.
    ///
    /// Example: `default = "{= project =}_{= model|plural =}"` reads `["model"]`.
    pub fn default_uses(&self) -> Vec<String> {
        let Some(Ok(pieces)) = self.default.as_deref().map(pieces) else {
            return Vec::new();
        };
        pieces
            .into_iter()
            .filter_map(|piece| match piece {
                Piece::Value { name, .. } if ![PROJECT, TIMESTAMP].contains(&name) => {
                    Some(name.to_string())
                }
                _ => None,
            })
            .fold(Vec::new(), |mut names, name| {
                if !names.contains(&name) {
                    names.push(name);
                }
                names
            })
    }
}

/// Spellbook's own query: the aggregates `model.toml` finds, each by its root's name
/// (`Workout`, or `catalog::Exercise` when two features share the name). A generator may not
/// declare a query of this name.
pub const ROOTS: &str = "roots";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputKind {
    /// A name in any case style (`cancel_table`, `CancelTable`), kept as its words.
    Ident,
    /// One of the values a query reads from the project; with `allow_new`, also a name the
    /// project does not have yet (a feature the plan's `[[uses]]` will create).
    Enum {
        one_of: String,
        allow_new: NewValues,
    },
    /// One of the values the generator itself lists (`choices = ["command", "query"]`).
    Fixed { choices: Vec<String> },
    /// Any text.
    Text,
    /// Items in one line of text (`name:text,price:int`), each read by the pattern (its parts,
    /// their labels and `applies_when`, and its flags); a part `keys_of` names must be a row key
    /// of that table.
    ///
    /// Example: `item = "{name}:{kind}"`, `keys_of = { kind = "kinds" }`.
    List {
        pattern: ItemPattern,
        keys_of: BTreeMap<String, String>,
        /// `[inputs.X.parts.Y]`: what the editors show for each part, by part name.
        parts: BTreeMap<String, ItemPartHints>,
    },
    /// The tables of the aggregate the root input `of` names, laid out by the rules of
    /// `model.toml`'s `[tables]`. The value is the person's changes to them, a comma list of
    /// `address=value` pairs (`Workout.entries=workout_entries,Workout.entries.sets.weight=table`);
    /// a template body sees the tables themselves.
    ///
    /// Example: `[inputs.tables] type = "tables"`, `of = "root"`.
    Tables { of: String },
    /// Tick boxes over a list in the model of the root input `of` (`from`, a list whose items
    /// have a `name`, such as `methods`). The value is a comma list of the ticked names; a
    /// template body sees the ticked items' records. An item whose `made` file (a one-line
    /// template over the values and `item`, the item's name) exists is not offered, and nor is
    /// an item whose flag `unless` names is set.
    ///
    /// Example: `type = "picks"`, `of = "root"`, `from = "methods"`, `unless = "edit"`,
    /// `made = "src/features/{= root_feature =}/usecases/{= item|snake =}.rs"`.
    Picks {
        of: String,
        from: String,
        made: Option<String>,
        unless: Option<String>,
    },
}

/// Whether an enum from a query takes a value the query does not find (`allow_new = true`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewValues {
    Refused,
    Allowed,
}

/// `[inputs.X.parts.Y]`: how the editors present one part of a list's item, beyond its label
/// and `applies_when` (which the pattern keeps, since reading an item needs them). Suggestions
/// are offered, never enforced (`keys_of` is what enforces).
///
/// Example: `help = "The table this field refers to, such as projects."`,
/// `suggest = ["query:tables"]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemPartHints {
    pub help: Option<String>,
    pub suggest: Vec<Suggestion>,
    /// `must_exist`: the part, when filled, must name a value a query finds.
    pub must_exist: Option<MustExist>,
}

/// `must_exist = { query = "tables", made_by = "crud", when = { kind = "ref" } }`: a filled part
/// must be one of the values `[query.tables]` finds, checked only for an item whose other parts
/// have the values `when` gives (all items when it is left out); otherwise the plan stops,
/// naming the generator that would make the missing value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MustExist {
    pub query: String,
    pub made_by: String,
    pub when: BTreeMap<String, String>,
}

/// One suggestion for a part: a word as it is, or every value a query of the generator finds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Suggestion {
    Word(String),
    /// `query:<name>`: the values of `[query.<name>]`.
    Query(String),
}

/// Whether two values are one name written two ways: the same snake form.
pub fn same_name(a: &str, b: &str) -> bool {
    words_of(a) == words_of(b)
}

impl InputKind {
    /// The kind as `generator.toml` writes it.
    pub fn word(&self) -> &'static str {
        match self {
            InputKind::Ident => "ident",
            InputKind::Enum { .. } | InputKind::Fixed { .. } => "enum",
            InputKind::Text => "text",
            InputKind::List { .. } => "list",
            InputKind::Tables { .. } => "tables",
            InputKind::Picks { .. } => "picks",
        }
    }
}

/// `[query.X]`: paths in the project matching a glob, each read as a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    /// A template over the inputs given so far; `*` is one path segment.
    pub glob: String,
    /// Globs, templates like `glob`, for paths the query leaves out (`{= dir =}/mod.rs`).
    pub exclude: Vec<String>,
    pub value: QueryValue,
}

/// What a matched path gives: `src/bistro/main.py` gives `bistro` (its parent folder's name),
/// `main` (its stem) or `src/bistro/main.py` (the path).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryValue {
    ParentFolder,
    Stem,
    Path,
}

/// `[[edits]]`: one file to create, or lines to put in a file that is there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// `create`: a new file.
    Create {
        /// The path, a template over the inputs and derived names.
        path: String,
        body: EditBody,
        on_exists: OnExists,
        /// `each = "<input>"`: one file per ticked item of a picks input (or item of a list
        /// input), each made with `item` bound to that item.
        each: Option<String>,
        when_input: WhenInput,
        /// Who keeps the file once it is written: the person, or spellbook (`owned = true`),
        /// which writes it again, whole, whenever its template would now give something else.
        owner: FileOwner,
    },
    /// `insert`: lines put in a file that is there (or that an earlier edit of the plan creates).
    ///
    /// Example: `insert = "{= module =}"`, `at = "end of imports"`, `text = "import os"`,
    /// `unless = { matches = "^import os$" }` adds the import once.
    Insert {
        /// The file, a template over the inputs and derived names.
        file: String,
        /// Where the lines go: phrases tried in order, the first that resolves wins.
        at: Vec<String>,
        body: EditBody,
        /// A regex (a template): when any line of the file matches it, the edit is skipped.
        unless: Option<String>,
        /// A phrase (a template): the edit happens only when it resolves in the file.
        when: Option<String>,
        on_missing: OnMissing,
        when_input: WhenInput,
    },
}

impl Edit {
    /// The path template of the file the edit writes or changes.
    pub fn path(&self) -> &str {
        match self {
            Edit::Create { path, .. } => path,
            Edit::Insert { file, .. } => file,
        }
    }

    pub fn body(&self) -> &EditBody {
        match self {
            Edit::Create { body, .. } | Edit::Insert { body, .. } => body,
        }
    }

    /// When the edit is made (`when_input`), over the one-line values.
    pub fn when_input(&self) -> &WhenInput {
        match self {
            Edit::Create { when_input, .. } | Edit::Insert { when_input, .. } => when_input,
        }
    }

    /// The input a create makes one file per item of (`each`); `None` for an insert.
    pub fn each(&self) -> Option<&str> {
        match self {
            Edit::Create { each, .. } => each.as_deref(),
            Edit::Insert { .. } => None,
        }
    }

    /// Whether spellbook owns the file the edit writes (`owned = true` on a create).
    pub fn is_owned(&self) -> bool {
        matches!(
            self,
            Edit::Create {
                owner: FileOwner::Spellbook,
                ..
            }
        )
    }

    /// The key that names the path: `create` or `insert`.
    pub fn word(&self) -> &'static str {
        match self {
            Edit::Create { .. } => "create",
            Edit::Insert { .. } => "insert",
        }
    }
}

/// Who keeps a created file once it is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileOwner {
    /// The person: the file is written once and is theirs from then on (the default).
    Person,
    /// Spellbook (`owned = true`): the file carries a first line saying so, is listed in
    /// `.sorcerer/spellbook/owned.toml`, and `spellbook sync` writes it again whenever its
    /// template would now give something else.
    Spellbook,
}

/// What an `insert` does when its file is not there or none of its phrases resolves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnMissing {
    /// Stop the plan, naming the edit and the phrase (the default).
    Error,
    /// Leave the file as it is.
    Skip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditBody {
    /// The name of a template file under `templates/`.
    Template(String),
    /// The text itself, written as it is.
    Text(String),
    /// `copy = "files/<path>"`: the file's path under `files/`, its bytes written unchanged (never
    /// rendered, so `{= =}` in it stays as it is; binary allowed).
    ///
    /// Example: `copy = "files/htmx.min.js"` is `Copy("htmx.min.js")`.
    Copy(String),
}

/// Where `copy` files sit in a generator's directory.
pub const FILES_DIR: &str = "files";

/// What to do when the file to create is already there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnExists {
    /// Stop the plan before anything is written (the default).
    Error,
    /// Leave the file as it is and say so.
    Skip,
}

/// `[holes.X]`: how a hole is filled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HoleSource {
    /// From a template over the inputs and derived names (`source = "derived"`): nobody writes
    /// it.
    Derived { value: String },
    /// By a person or a model, as any hole without `[holes.X]` is; the table only names the
    /// guide sent with it (`guide = "mapping"`).
    Filled { guide: Option<Guide> },
}

/// A Markdown file beside a generator that explains how to fill a hole, sent whole to the
/// filler with the hole's one-line instruction.
///
/// Example: `[holes.to_rows] guide = "mapping"` in the generator `persistence` is the guide
/// `mapping` at `.sorcerer/spellbook/generators/persistence/guidance/mapping.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guide {
    pub name: String,
    /// Where the file is, with `/`: from the generator's folder as read
    /// (`guidance/mapping.md`), from the project's root once the generator is loaded.
    pub path: String,
}

/// The folder beside `generator.toml` that holds a generator's guides.
pub const GUIDANCE_DIR: &str = "guidance";

impl Generator {
    /// The generator with every guide's path taken from the project's root, for a generator
    /// whose folder is `folder` there.
    ///
    /// Example: with `folder = ".sorcerer/spellbook/generators/persistence"`, the guide path
    /// `guidance/mapping.md` becomes
    /// `.sorcerer/spellbook/generators/persistence/guidance/mapping.md`.
    pub fn with_guides_in(self, folder: &str) -> Generator {
        let holes = self
            .holes
            .into_iter()
            .map(|(name, source)| match source {
                HoleSource::Filled { guide: Some(guide) } => {
                    let path = format!("{folder}/{}", guide.path);
                    let guide = Some(Guide { path, ..guide });
                    (name, HoleSource::Filled { guide })
                }
                other => (name, other),
            })
            .collect();
        Generator { holes, ..self }
    }

    /// The guides the generator's holes name, by hole.
    pub fn guides(&self) -> impl Iterator<Item = (&str, &Guide)> {
        self.holes.iter().filter_map(|(name, source)| match source {
            HoleSource::Filled { guide: Some(guide) } => Some((name.as_str(), guide)),
            _ => None,
        })
    }
}

const TOP_KEYS: &[&str] = &[
    "name",
    "summary",
    "description",
    "language",
    "examples",
    "inputs",
    "query",
    "derive",
    "edits",
    "holes",
    "context",
    "uses",
    "notes",
    "refuse",
];
const REFUSE_KEYS: &[&str] = &["for", "when", "say"];
const NOTES_KEYS: &[&str] = &["after"];
const USE_KEYS: &[&str] = &["generator", "with", "unless", "first"];
const INPUT_KEYS: &[&str] = &[
    "type",
    "one_of",
    "choices",
    "allow_new",
    "item",
    "keys_of",
    "parts",
    "flags",
    "of",
    "label",
    "help",
    "prompt",
    "optional",
    "default",
    "from",
    "made",
    "unless",
    "remember",
    "asked_when",
];
const PART_KEYS: &[&str] = &[
    "label",
    "help",
    "suggest",
    "must_exist",
    "applies_when",
    "except",
];
const FLAG_KEYS: &[&str] = &["word", "label", "help", "applies_when"];
const OPTIONAL_FLAG_KEYS: &[&str] = &["label", "help"];
const MUST_EXIST_KEYS: &[&str] = &["query", "made_by", "when"];
const QUERY_KEYS: &[&str] = &["glob", "exclude", "value"];
const EDIT_KEYS: &[&str] = &[
    "create",
    "insert",
    "at",
    "template",
    "text",
    "copy",
    "on_exists",
    "unless",
    "when",
    "on_missing",
    "each",
    "when_input",
    "owned",
];
const CREATE_ONLY: &[&str] = &["on_exists", "copy", "each", "owned"];
const INSERT_ONLY: &[&str] = &["at", "unless", "when", "on_missing"];
const HOLE_KEYS: &[&str] = &["source", "value", "guide"];

/// Reads a generator from its `generator.toml` text and its templates, key by key. The first
/// problem is the error, as one sentence naming where it is (`[inputs.app] type: …`).
///
/// Example: a file with `content = ""` in an edit is refused with
/// `[[edits]] 1: `content` is not a key; write `text``.
pub fn read_generator(
    id: &str,
    text: &str,
    templates: BTreeMap<String, String>,
) -> Result<Generator, String> {
    let table: Table = toml::from_str(text).map_err(|e| e.message().to_string())?;
    let top = Keys::new("", &table);
    top.refuse_unknown(TOP_KEYS)?;
    Ok(Generator {
        id: id.to_string(),
        name: top.text("name")?.unwrap_or_else(|| id.to_string()),
        summary: top.text("summary")?.unwrap_or_default(),
        description: top.text("description")?.unwrap_or_default(),
        language: top.required_text("language")?,
        examples: top.texts("examples")?,
        inputs: in_file_order(&top.tables("inputs")?, &section_order(text, "inputs"))
            .into_iter()
            .map(|(name, table)| {
                let flag_order = section_order(text, &format!("inputs\\.{name}\\.flags"));
                Ok((name.clone(), input(&name, table, &flag_order)?))
            })
            .collect::<Result<_, String>>()?,
        queries: top
            .tables("query")?
            .into_iter()
            .map(|(name, table)| Ok((name.clone(), query(name, table)?)))
            .collect::<Result<_, String>>()?,
        derive: derive(text, &top)?,
        edits: edits(&top)?,
        holes: top
            .tables("holes")?
            .into_iter()
            .map(|(name, table)| Ok((name.clone(), hole(name, table)?)))
            .collect::<Result<_, String>>()?,
        context: top.texts("context")?,
        templates,
        uses: uses(&top)?,
        files: BTreeMap::new(),
        notes_after: notes_after(&top)?,
        refusals: refusals(&top)?,
        tables: Tables::default(),
        model: None,
    })
}

/// `[notes] after`: the lines to print once the plan lands, in order.
fn notes_after(top: &Keys) -> Result<Vec<String>, String> {
    let Some(value) = top.table.get("notes") else {
        return Ok(Vec::new());
    };
    let table = value
        .as_table()
        .ok_or_else(|| "[notes] must be a table, `after = [\"…\"]`".to_string())?;
    let keys = Keys::new("[notes]", table);
    keys.refuse_unknown(NOTES_KEYS)?;
    keys.texts("after")
}

/// `[[refuse]]`: each its loops (`for`, none when left out), its condition (`when`) and its
/// sentence (`say`), both required.
fn refusals(top: &Keys) -> Result<Vec<Refusal>, String> {
    let Some(value) = top.table.get("refuse") else {
        return Ok(Vec::new());
    };
    let list = value
        .as_array()
        .ok_or_else(|| "refuse must be written as [[refuse]] tables".to_string())?;
    list.iter()
        .enumerate()
        .map(|(i, value)| {
            let place = format!("[[refuse]] {}", i + 1);
            let table = value
                .as_table()
                .ok_or_else(|| format!("{place}: must be a table"))?;
            let keys = Keys::new(&place, table);
            keys.refuse_unknown(REFUSE_KEYS)?;
            Ok(Refusal {
                loops: keys.texts("for")?,
                when: keys.required_text("when")?,
                say: keys.required_text("say")?,
            })
        })
        .collect()
}

/// `[[uses]]`: each a generator id and its `with`.
fn uses(top: &Keys) -> Result<Vec<Use>, String> {
    let Some(value) = top.table.get("uses") else {
        return Ok(Vec::new());
    };
    let list = value
        .as_array()
        .ok_or_else(|| "uses must be written as [[uses]] tables".to_string())?;
    list.iter()
        .enumerate()
        .map(|(i, value)| {
            let place = format!("[[uses]] {}", i + 1);
            let table = value
                .as_table()
                .ok_or_else(|| format!("{place}: must be a table"))?;
            let keys = Keys::new(&place, table);
            keys.refuse_unknown(USE_KEYS)?;
            let with = match table.get("with") {
                None => BTreeMap::new(),
                Some(Value::Table(with)) => with
                    .iter()
                    .map(|(name, value)| match value {
                        Value::String(text) => Ok((name.clone(), text.clone())),
                        _ => Err(keys.at(&format!("with.{name} is a template (text)"))),
                    })
                    .collect::<Result<_, String>>()?,
                Some(_) => return Err(keys.at("with is a table of input = template")),
            };
            Ok(Use {
                generator: keys.required_text("generator")?,
                with,
                unless_exists: keys.inner_text("unless", "exists")?,
                order: if keys.flag("first")? {
                    UseOrder::BeforeOwnEdits
                } else {
                    UseOrder::AfterOwnEdits
                },
            })
        })
        .collect()
}

/// One `[inputs.X]`; `flag_order` is the order the file writes a list's `[inputs.X.flags.Y]`.
fn input(name: &str, table: &Table, flag_order: &[String]) -> Result<Input, String> {
    let keys = Keys::new(&format!("[inputs.{name}]"), table);
    keys.refuse_unknown(INPUT_KEYS)?;
    let kind = match keys.required_text("type")?.as_str() {
        "ident" => InputKind::Ident,
        "text" => InputKind::Text,
        "enum" => enum_kind(&keys, table)?,
        "list" => list_kind(&keys, flag_order)?,
        "tables" => tables_kind(&keys)?,
        "picks" => picks_kind(&keys)?,
        other => {
            return Err(keys.at(&unknown_value_text(
                "type",
                other,
                &["ident", "enum", "text", "list", "tables", "picks"],
            )));
        }
    };
    refuse_keys_of_other_types(&keys, &kind)?;
    let (label, prompt) = (keys.text("label")?, keys.text("prompt")?);
    if label.is_none() && prompt.is_none() {
        return Err(keys
            .at("give label (a short name to show, \"Feature\") or prompt (the question to ask)"));
    }
    let default = keys.text("default")?;
    if let (InputKind::Fixed { choices }, Some(value)) = (&kind, &default)
        && !choices.contains(value)
    {
        return Err(keys.at(&format!(
            "default \"{value}\" is not one of the choices ({})",
            choices.join(", ")
        )));
    }
    Ok(Input {
        kind,
        prompt: prompt.unwrap_or_default(),
        label,
        help: keys.text("help")?,
        optional: keys.flag("optional")?,
        default,
        asked_when: AskedWhen(keys.text_table("asked_when")?),
        remember: match keys.flag("remember")? {
            true => Remember::Yes,
            false => Remember::No,
        },
    })
}

/// A picks input's `of` (the root input) and `from` (the list of its model), both required,
/// and its optional `made` and `unless`.
fn picks_kind(keys: &Keys) -> Result<InputKind, String> {
    let of = keys.text("of")?.ok_or_else(|| {
        keys.at("a picks input needs `of`, the root input whose model it ticks over (\"root\")")
    })?;
    let from = keys.text("from")?.ok_or_else(|| {
        keys.at("a picks input needs `from`, the list of the model it ticks over (\"methods\")")
    })?;
    Ok(InputKind::Picks {
        of,
        from,
        made: keys.text("made")?,
        unless: keys.text("unless")?,
    })
}

/// A tables input's `of`, required: the root input whose aggregate it lays out.
fn tables_kind(keys: &Keys) -> Result<InputKind, String> {
    let of = keys.text("of")?.ok_or_else(|| {
        keys.at("a tables input needs `of`, the root input whose tables it lays out (\"root\")")
    })?;
    Ok(InputKind::Tables { of })
}

/// `one_of` and `choices` belong to an enum, `item` and `keys_of` to a list, `of` to a tables
/// input.
fn refuse_keys_of_other_types(keys: &Keys, kind: &InputKind) -> Result<(), String> {
    let is_enum = matches!(kind, InputKind::Enum { .. } | InputKind::Fixed { .. });
    let is_list = matches!(kind, InputKind::List { .. });
    let is_query_enum = matches!(kind, InputKind::Enum { .. });
    let is_tables = matches!(kind, InputKind::Tables { .. });
    let is_picks = matches!(kind, InputKind::Picks { .. });
    let others = [
        ("one_of", "enum", is_enum),
        ("choices", "enum", is_enum),
        ("allow_new", "enum with one_of", is_query_enum),
        ("item", "list", is_list),
        ("keys_of", "list", is_list),
        ("parts", "list", is_list),
        ("flags", "list", is_list),
        ("of", "tables or picks", is_tables || is_picks),
        ("from", "picks", is_picks),
        ("made", "picks", is_picks),
        ("unless", "picks", is_picks),
    ];
    match others
        .iter()
        .find(|(key, _, belongs)| !belongs && keys.table.contains_key(*key))
    {
        Some((key, owner, _)) => {
            Err(keys.at(&format!("{key} belongs to an input of type \"{owner}\"")))
        }
        None => Ok(()),
    }
}

/// A list's item pattern (`item`, required), the parts checked against tables (`keys_of`), each
/// part's `[inputs.X.parts.Y]` and each flag's `[inputs.X.flags.Y]`, in `flag_order`.
fn list_kind(keys: &Keys, flag_order: &[String]) -> Result<InputKind, String> {
    let written = keys.text("item")?.ok_or_else(|| {
        keys.at("a list needs `item`, the pattern of one item (\"{name}:{kind}\")")
    })?;
    let pattern = ItemPattern::parse(&written).map_err(|why| keys.at(&format!("item: {why}")))?;
    let keys_of = keys.text_table("keys_of")?;
    refuse_parts_not_in(keys, &pattern, "keys_of", keys_of.keys())?;
    let part_tables = keys.tables("parts")?;
    refuse_parts_not_in(keys, &pattern, "parts", part_tables.keys().copied())?;
    let (pattern, parts) = part_tables.into_iter().try_fold(
        (pattern, BTreeMap::new()),
        |(pattern, mut parts), (part, table)| {
            let (pattern, hints) = part_read(keys, pattern, part, table)?;
            parts.insert(part.clone(), hints);
            Ok::<_, String>((pattern, parts))
        },
    )?;
    refuse_unknown_must_exist_when(keys, &pattern, &parts)?;
    let pattern = with_flags(keys, pattern, flag_order)?;
    Ok(InputKind::List {
        pattern,
        keys_of,
        parts,
    })
}

/// Refuses a part name under `key` (`keys_of`, `parts`) that the pattern lacks.
fn refuse_parts_not_in<'n>(
    keys: &Keys,
    pattern: &ItemPattern,
    key: &str,
    mut named: impl Iterator<Item = &'n String>,
) -> Result<(), String> {
    match named.find(|part| !pattern.has_part(part)) {
        Some(part) => Err(keys.at(&format!(
            "{key} names `{part}`, which is not a part of `{}`",
            pattern.written()
        ))),
        None => Ok(()),
    }
}

fn refuse_unknown_must_exist_when(
    keys: &Keys,
    pattern: &ItemPattern,
    parts: &BTreeMap<String, ItemPartHints>,
) -> Result<(), String> {
    let unknown_when = parts.iter().find_map(|(part, hints)| {
        let when = &hints.must_exist.as_ref()?.when;
        when.keys()
            .find(|other| !pattern.has_part(other))
            .map(|other| (part, other))
    });
    match unknown_when {
        Some((part, other)) => Err(keys.at(&format!(
            "parts.{part}.must_exist when names `{other}`, which is not a part of `{}`",
            pattern.written()
        ))),
        None => Ok(()),
    }
}

/// `[inputs.X.parts.Y]`: the part's label, `applies_when` and `except` set on the pattern, and
/// its help, suggestions (`query:<name>` names a query) and `must_exist` as hints.
fn part_read(
    input: &Keys,
    pattern: ItemPattern,
    part: &str,
    table: &Table,
) -> Result<(ItemPattern, ItemPartHints), String> {
    let keys = Keys::new(&input.inner_place("parts", part), table);
    keys.refuse_unknown(PART_KEYS)?;
    let suggest = keys
        .texts("suggest")?
        .into_iter()
        .map(|word| match word.strip_prefix("query:") {
            Some(query) => Suggestion::Query(query.to_string()),
            None => Suggestion::Word(word),
        })
        .collect();
    let pattern = match keys.text("label")? {
        Some(label) => pattern.with_part_label(part, label),
        None => pattern,
    };
    let pattern = pattern
        .with_part_applies_when(part, keys.applies_when()?)
        .map_err(|why| format!("{} {why}", keys.place))?
        .with_part_except(part, keys.texts("except")?);
    let hints = ItemPartHints {
        help: keys.text("help")?,
        suggest,
        must_exist: must_exist(&keys)?,
    };
    Ok((pattern, hints))
}

/// The pattern with each `[inputs.X.flags.Y]` in the file's order: a declared flag (its word,
/// the name when left out), or the built-in `optional`'s label and help.
fn with_flags(
    input: &Keys,
    pattern: ItemPattern,
    flag_order: &[String],
) -> Result<ItemPattern, String> {
    let tables = input.tables("flags")?;
    in_file_order(&tables, flag_order)
        .into_iter()
        .try_fold(pattern, |pattern, (name, table)| {
            let keys = Keys::new(&input.inner_place("flags", &name), table);
            if name == OPTIONAL {
                return optional_flag_words(&keys, pattern);
            }
            keys.refuse_unknown(FLAG_KEYS)?;
            let word = keys.text("word")?.unwrap_or_else(|| name.clone());
            let declared = ItemFlag::word(&name, &word);
            let flag = ItemFlag {
                label: keys.text("label")?.unwrap_or(declared.label.clone()),
                help: keys.text("help")?,
                applies_when: keys.applies_when()?,
                ..declared
            };
            pattern.with_flag(flag).map_err(|why| keys.at(&why))
        })
}

/// `[inputs.X.flags.optional]`: only the words of the built-in flag; its spelling is `?`.
fn optional_flag_words(keys: &Keys, pattern: ItemPattern) -> Result<ItemPattern, String> {
    if keys
        .table
        .keys()
        .any(|key| !OPTIONAL_FLAG_KEYS.contains(&key.as_str()))
    {
        return Err(keys.at("the built-in flag is written `?`; it takes only label and help"));
    }
    Ok(pattern.with_optional_words(keys.text("label")?, keys.text("help")?))
}

/// `must_exist = { query, made_by, when? }` of a part, when it has one.
fn must_exist(part: &Keys) -> Result<Option<MustExist>, String> {
    let Some(value) = part.table.get("must_exist") else {
        return Ok(None);
    };
    let table = value.as_table().ok_or_else(|| {
        part.at("must_exist is a table, `{ query = \"…\", made_by = \"…\", when = { part = \"value\" } }`")
    })?;
    let keys = Keys::new(&format!("{} must_exist", part.place), table);
    keys.refuse_unknown(MUST_EXIST_KEYS)?;
    Ok(Some(MustExist {
        query: keys.required_text("query")?,
        made_by: keys.required_text("made_by")?,
        when: keys.text_table("when")?,
    }))
}

/// An enum's values come from a project query (`one_of`) or from the generator (`choices`),
/// one of the two.
fn enum_kind(keys: &Keys, table: &Table) -> Result<InputKind, String> {
    match (table.contains_key("one_of"), table.contains_key("choices")) {
        (true, true) => {
            Err(keys.at("an enum has `one_of` (a query) or `choices` (a list), not both"))
        }
        (false, true) => {
            let choices = keys.texts("choices")?;
            if choices.is_empty() {
                return Err(keys.at("choices must list at least one value"));
            }
            Ok(InputKind::Fixed { choices })
        }
        _ => Ok(InputKind::Enum {
            one_of: keys.required_text("one_of")?,
            allow_new: if keys.flag("allow_new")? {
                NewValues::Allowed
            } else {
                NewValues::Refused
            },
        }),
    }
}

fn query(name: &str, table: &Table) -> Result<Query, String> {
    let keys = Keys::new(&format!("[query.{name}]"), table);
    keys.refuse_unknown(QUERY_KEYS)?;
    let value = match keys.required_text("value")?.as_str() {
        "parent folder" => QueryValue::ParentFolder,
        "stem" => QueryValue::Stem,
        "path" => QueryValue::Path,
        other => {
            return Err(keys.at(&unknown_value_text(
                "value",
                other,
                &["parent folder", "stem", "path"],
            )));
        }
    };
    Ok(Query {
        glob: keys.required_text("glob")?,
        exclude: keys.texts("exclude")?,
        value,
    })
}

fn derive(text: &str, top: &Keys) -> Result<Vec<(String, String)>, String> {
    let Some(value) = top.table.get("derive") else {
        return Ok(Vec::new());
    };
    let table = value
        .as_table()
        .ok_or_else(|| "[derive] must be a table of names".to_string())?;
    let keys = Keys::new("[derive]", table);
    let order = derive_order(text);
    in_file_order(&table.iter().collect(), &order)
        .into_iter()
        .map(|(name, _)| Ok((name.clone(), keys.required_text(&name)?)))
        .collect()
}

fn edits(top: &Keys) -> Result<Vec<Edit>, String> {
    let Some(value) = top.table.get("edits") else {
        return Ok(Vec::new());
    };
    let list = value
        .as_array()
        .ok_or_else(|| "edits must be written as [[edits]] tables".to_string())?;
    list.iter()
        .enumerate()
        .map(|(i, value)| {
            let table = value
                .as_table()
                .ok_or_else(|| format!("[[edits]] {}: must be a table", i + 1))?;
            edit(i + 1, table)
        })
        .collect()
}

fn edit(number: usize, table: &Table) -> Result<Edit, String> {
    let keys = Keys::new(&format!("[[edits]] {number}"), table);
    keys.refuse_unknown(EDIT_KEYS)?;
    let body = edit_body(&keys)?;
    match (keys.text("create")?, keys.text("insert")?) {
        (Some(path), None) => {
            keys.refuse_keys_of_the_other("create", INSERT_ONLY)?;
            keys.refuse_keys_beside_owned()?;
            Ok(Edit::Create {
                path,
                body,
                each: keys.text("each")?,
                when_input: keys.when_input()?,
                owner: match keys.flag("owned")? {
                    true => FileOwner::Spellbook,
                    false => FileOwner::Person,
                },
                on_exists: match keys.text("on_exists")?.as_deref() {
                    None | Some("error") => OnExists::Error,
                    Some("skip") => OnExists::Skip,
                    Some(other) => {
                        return Err(keys.at(&unknown_value_text(
                            "on_exists",
                            other,
                            &["error", "skip"],
                        )));
                    }
                },
            })
        }
        (None, Some(file)) => {
            keys.refuse_keys_of_the_other("insert", CREATE_ONLY)?;
            Ok(Edit::Insert {
                file,
                at: keys.phrases("at")?,
                body,
                unless: keys.inner_text("unless", "matches")?,
                when: keys.inner_text("when", "found")?,
                when_input: keys.when_input()?,
                on_missing: match keys.text("on_missing")?.as_deref() {
                    None | Some("error") => OnMissing::Error,
                    Some("skip") => OnMissing::Skip,
                    Some(other) => {
                        return Err(keys.at(&unknown_value_text(
                            "on_missing",
                            other,
                            &["error", "skip"],
                        )));
                    }
                },
            })
        }
        (Some(_), Some(_)) => Err(keys.at("give create or insert, not both")),
        (None, None) => {
            Err(keys.at("give create (a new file) or insert (lines in a file that is there)"))
        }
    }
}

/// "owned = true goes without each: spellbook writes an owned file again, whole, from one
/// template and the inputs it was made with".
fn owned_with_text(key: &str) -> String {
    format!(
        "owned = true goes without {key}: spellbook writes an owned file again, whole, from one \
         template and the inputs it was made with"
    )
}

/// What an edit writes: a template, a text, or a file copied from `files/`, exactly one.
fn edit_body(keys: &Keys) -> Result<EditBody, String> {
    let copy = match keys.text("copy")? {
        Some(path) => Some(copied_file(&path).map_err(|why| keys.at(&why))?),
        None => None,
    };
    let given = [
        keys.text("template")?.map(EditBody::Template),
        keys.text("text")?.map(EditBody::Text),
        copy,
    ];
    let mut bodies = given.into_iter().flatten();
    match (bodies.next(), bodies.next()) {
        (Some(body), None) => Ok(body),
        (Some(_), Some(_)) => Err(keys.at("give one of template, text or copy")),
        (None, _) => {
            Err(keys
                .at("give template (a file under templates/), text, or copy (a file under files/)"))
        }
    }
}

/// `copy`'s value: a path under `files/`, kept as its path there.
///
/// Example: `files/fonts/inter.woff2` is `fonts/inter.woff2`; `templates/x.dt` is refused.
fn copied_file(path: &str) -> Result<EditBody, String> {
    match path.strip_prefix(&format!("{FILES_DIR}/")) {
        Some(inside) if !inside.is_empty() && !inside.split('/').any(|part| part == "..") => {
            Ok(EditBody::Copy(inside.to_string()))
        }
        _ => Err(format!(
            "copy = \"{path}\": write a path under {FILES_DIR}/ (copy = \"{FILES_DIR}/<file>\")"
        )),
    }
}

/// `[holes.X]`: `source = "derived"` with its `value`, or, with no `source`, a hole someone
/// fills that may name its guide (`guide = "mapping"`, the file `guidance/mapping.md`).
fn hole(name: &str, table: &Table) -> Result<HoleSource, String> {
    let keys = Keys::new(&format!("[holes.{name}]"), table);
    keys.refuse_unknown(HOLE_KEYS)?;
    let guide = keys.text("guide")?.map(|guide| Guide {
        path: format!("{GUIDANCE_DIR}/{guide}.md"),
        name: guide,
    });
    if let Some(guide) = &guide
        && !is_a_plain_name(&guide.name)
    {
        return Err(keys.at(&format!(
            "guide = \"{}\": name a file in {GUIDANCE_DIR}/ without `.md` (guide = \"mapping\")",
            guide.name
        )));
    }
    match keys.text("source")?.as_deref() {
        None => Ok(HoleSource::Filled { guide }),
        Some("derived") if guide.is_some() => Err(keys.at(
            "a derived hole is filled from its value, so nobody reads a guide: drop `guide`",
        )),
        Some("derived") => Ok(HoleSource::Derived {
            value: keys.required_text("value")?,
        }),
        Some(other) => Err(keys.at(&format!(
            "source = \"{other}\" is not one spellbook knows; M1 has source = \"derived\", and \
             a hole someone fills is written in the template as {{= ? {name}: kind | what belongs there =}}"
        ))),
    }
}

/// Letters, digits, `_` and `-`, at least one: a name that is a file's name and nothing more.
fn is_a_plain_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// The names of `[inputs.X]` (or another section) in the order the file writes their headers.
/// The workspace's `toml` sorts a table's keys, so the order is read from the text.
fn section_order(text: &str, section: &str) -> Vec<String> {
    let header = Regex::new(&format!(r"(?m)^\s*\[{section}\.([A-Za-z0-9_-]+)\]")).expect("regex");
    header
        .captures_iter(text)
        .map(|found| found[1].to_string())
        .collect()
}

/// The names `[derive]` sets, in the order the file writes them.
fn derive_order(text: &str) -> Vec<String> {
    let line = Regex::new(r"^\s*([A-Za-z0-9_]+)\s*=").expect("regex");
    text.lines()
        .skip_while(|row| row.trim() != "[derive]")
        .skip(1)
        .take_while(|row| !row.trim_start().starts_with('['))
        .filter_map(|row| line.captures(row).map(|found| found[1].to_string()))
        .collect()
}

/// The entries in the order given, then any the order missed, in name order.
fn in_file_order<V: Copy>(entries: &BTreeMap<&String, V>, order: &[String]) -> Vec<(String, V)> {
    let ordered = order
        .iter()
        .filter_map(|name| entries.get_key_value(name).map(|(k, v)| ((*k).clone(), *v)));
    let missed = entries
        .iter()
        .filter(|(name, _)| !order.contains(name))
        .map(|(k, v)| ((*k).clone(), *v));
    ordered.chain(missed).collect()
}

/// One table's keys, read with errors that name where they are.
struct Keys<'t> {
    place: String,
    table: &'t Table,
}

impl<'t> Keys<'t> {
    fn new(place: &str, table: &'t Table) -> Keys<'t> {
        Keys {
            place: place.to_string(),
            table,
        }
    }

    /// A sentence prefixed with where it is: `[inputs.app] type: …`.
    fn at(&self, why: &str) -> String {
        if self.place.is_empty() {
            why.to_string()
        } else {
            format!("{}: {why}", self.place)
        }
    }

    fn refuse_unknown(&self, known: &[&str]) -> Result<(), String> {
        match self.table.keys().find(|key| !known.contains(&key.as_str())) {
            Some(key) => Err(self.at(&unknown_key_text(key, known))),
            None => Ok(()),
        }
    }

    fn text(&self, key: &str) -> Result<Option<String>, String> {
        match self.table.get(key) {
            None => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            Some(_) => Err(self.at(&format!("{key} must be text"))),
        }
    }

    fn required_text(&self, key: &str) -> Result<String, String> {
        self.text(key)?
            .ok_or_else(|| self.at(&format!("{key} is missing")))
    }

    fn flag(&self, key: &str) -> Result<bool, String> {
        match self.table.get(key) {
            None => Ok(false),
            Some(Value::Boolean(on)) => Ok(*on),
            Some(_) => Err(self.at(&format!("{key} must be true or false"))),
        }
    }

    /// A key of the other kind of edit: `on_exists` in an `insert`, `at` in a `create`.
    /// An owned create is written again whole, from one template, at every sync: it takes no
    /// `on_exists` (a file there already is either its own or stops the plan), no `copy` (a
    /// copy is never rendered) and no `each` (the ticks are not there at a sync).
    fn refuse_keys_beside_owned(&self) -> Result<(), String> {
        if !self.flag("owned")? {
            return Ok(());
        }
        match ["on_exists", "copy", "each"]
            .into_iter()
            .find(|key| self.table.contains_key(*key))
        {
            Some(key) => Err(self.at(&owned_with_text(key))),
            None => Ok(()),
        }
    }

    fn refuse_keys_of_the_other(&self, word: &str, others: &[&str]) -> Result<(), String> {
        match others.iter().find(|key| self.table.contains_key(**key)) {
            Some(key) => Err(self.at(&format!("`{key}` does not go with {word}"))),
            None => Ok(()),
        }
    }

    /// `at`: one phrase or a list of them, at least one.
    fn phrases(&self, key: &str) -> Result<Vec<String>, String> {
        let phrases = match self.table.get(key) {
            None => Vec::new(),
            Some(Value::String(one)) => vec![one.clone()],
            Some(_) => self.texts(key)?,
        };
        if phrases.is_empty() {
            return Err(self.at(&format!(
                "{key} is missing: where the lines go (\"end of imports\", or a list tried in order)"
            )));
        }
        Ok(phrases)
    }

    /// A one-key table's text: `unless = { matches = "…" }`.
    fn inner_text(&self, key: &str, inner: &str) -> Result<Option<String>, String> {
        let Some(value) = self.table.get(key) else {
            return Ok(None);
        };
        let shape = || self.at(&format!("{key} is a table, `{{ {inner} = \"…\" }}`"));
        let table = value.as_table().ok_or_else(shape)?;
        match (table.len(), table.get(inner)) {
            (1, Some(Value::String(text))) => Ok(Some(text.clone())),
            _ => Err(shape()),
        }
    }

    /// A table of texts: `keys_of = { kind = "kinds" }`; none when the key is absent.
    fn text_table(&self, key: &str) -> Result<BTreeMap<String, String>, String> {
        let Some(value) = self.table.get(key) else {
            return Ok(BTreeMap::new());
        };
        let shape = || {
            self.at(&format!(
                "{key} is a table of texts, `{{ part = \"table\" }}`"
            ))
        };
        value
            .as_table()
            .ok_or_else(shape)?
            .iter()
            .map(|(name, value)| match value {
                Value::String(text) => Ok((name.clone(), text.clone())),
                _ => Err(shape()),
            })
            .collect()
    }

    /// Where a table inside this one is: `[inputs.fields]` and `parts`, `kind` give
    /// `[inputs.fields.parts.kind]`.
    fn inner_place(&self, key: &str, name: &str) -> String {
        format!("{}.{key}.{name}]", self.place.trim_end_matches(']'))
    }

    /// `applies_when = { kind = "ref" }` or `{ kind = ["text", "int"] }`: each value one text or
    /// a list of them; always when the key is absent.
    fn applies_when(&self) -> Result<AppliesWhen, String> {
        let Some(value) = self.table.get("applies_when") else {
            return Ok(AppliesWhen::default());
        };
        let shape = || {
            self.at(
                "applies_when is a table, `{ part = \"value\" }` or `{ part = [\"a\", \"b\"] }`",
            )
        };
        let values = |value: &Value| match value {
            Value::String(one) => Some(vec![one.clone()]),
            Value::Array(list) => list
                .iter()
                .map(|item| item.as_str().map(str::to_string))
                .collect(),
            _ => None,
        };
        value
            .as_table()
            .ok_or_else(shape)?
            .iter()
            .map(|(part, value)| Ok((part.clone(), values(value).ok_or_else(shape)?)))
            .collect::<Result<_, String>>()
            .map(AppliesWhen)
    }

    /// `when_input = { writes = ["any-signed-in", ""] }`: each value one text or a list of
    /// them; always when the key is absent.
    fn when_input(&self) -> Result<WhenInput, String> {
        let Some(value) = self.table.get("when_input") else {
            return Ok(WhenInput::default());
        };
        let shape = || {
            self.at("when_input is a table, `{ input = \"value\" }` or `{ input = [\"a\", \"\"] }`")
        };
        let values = |value: &Value| match value {
            Value::String(one) => Some(vec![one.clone()]),
            Value::Array(list) => list
                .iter()
                .map(|item| item.as_str().map(str::to_string))
                .collect(),
            _ => None,
        };
        value
            .as_table()
            .ok_or_else(shape)?
            .iter()
            .map(|(name, value)| Ok((name.clone(), values(value).ok_or_else(shape)?)))
            .collect::<Result<_, String>>()
            .map(WhenInput)
    }

    fn texts(&self, key: &str) -> Result<Vec<String>, String> {
        let Some(value) = self.table.get(key) else {
            return Ok(Vec::new());
        };
        value
            .as_array()
            .and_then(|list| {
                list.iter()
                    .map(|item| item.as_str().map(str::to_string))
                    .collect::<Option<Vec<_>>>()
            })
            .ok_or_else(|| self.at(&format!("{key} must be a list of text")))
    }

    fn tables(&self, key: &str) -> Result<BTreeMap<&'t String, &'t Table>, String> {
        let Some(value) = self.table.get(key) else {
            return Ok(BTreeMap::new());
        };
        let table = value
            .as_table()
            .ok_or_else(|| self.at(&format!("{key} must be written as [{key}.NAME] tables")))?;
        table
            .iter()
            .map(|(name, entry)| match entry {
                Value::Table(inner) => Ok((name, inner)),
                _ => Err(self.at(&format!("[{key}.{name}] must be a table"))),
            })
            .collect()
    }
}
