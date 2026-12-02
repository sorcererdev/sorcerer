//! The pack's model conventions, `.sorcerer/spellbook/model.toml`: where aggregates live and how
//! a type's name says what it is. About ten lines, each a convention rather than an interface:
//!
//! ```toml
//! roots     = "src/features/{feature}/domain/*.rs"   # where aggregates live, one per file
//! exclude   = ["src/features/accounts/**", "**/mod.rs"]
//! id        = "{= name =}Id"        # a root has a field of its own id type
//! reference = "{= target =}Id"      # an id of a type defined in another file
//! owner     = "UserId"              # a root with a field of this type is one person's
//! kinds     = { table = "kinds", type = "rust", also = "accepts", suffix = "suffix", import = "import" }
//! rebuild   = "from_parts"          # the function generated code rebuilds a type with
//! stored    = "src/features/{= feature =}/ports/{= name|snake =}_repo.rs"
//! constructor = "new"               # the function that makes a new root (create)
//! edit        = "edit"              # the changing method that edits a root's values (update)
//! fields      = "public"            # every field of a root and its owned types is public
//!
//! [tables]                          # how an aggregate's tables are named (see table_layout)
//! table    = "{= name|snake|plural =}"
//! …
//! ```

use std::collections::{BTreeMap, BTreeSet};

use sorcerer_core::domain::templates::{Piece, fill, pieces};

use crate::domain::table_layout::Judgement;
use toml::{Table, Value};

use crate::domain::generator_problems::unknown_key_text;
use crate::domain::path_pattern::PathPattern;
use crate::domain::tables::{Rows, TABLES_FILE, Tables};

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
    "constructor",
    "edit",
    "fields",
    "tables",
];

/// The keys of `kinds = { … }`.
const KINDS_KEYS: &[&str] = &["table", "type", "also", "suffix", "import"];

/// The keys of `[tables]`: each naming template with the names it may use, then the others.
const TABLE_TEMPLATES: &[(&str, &[&str])] = &[
    ("table", &["name"]),
    ("list", &["parent", "field"]),
    ("id", &[]),
    ("parent", &["parent"]),
    ("position", &[]),
    ("column", &["field", "suffix"]),
    ("inline", &["field", "part"]),
    ("tag", &["field"]),
    ("variant", &["variant", "part"]),
    ("value", &[]),
    ("present", &["field"]),
];
const TABLE_OTHER_KEYS: &[&str] = &[
    "shown",
    "names",
    "kinds",
    "judgement",
    "owner_on",
    "child_key",
    "ordered_lists",
];

/// The keys of `[tables] kinds = { … }`: the kinds of the columns the rules add.
const ADDED_KINDS_KEYS: &[&str] = &["id", "position", "variant", "owner", "presence"];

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
    /// The name of the public function of a root, taking no receiver, that makes a new one
    /// (`new`); `None` when no constructor is read.
    pub constructor: Option<String>,
    /// The name of the changing method that edits a root's own values (`edit`); `None` when no
    /// method is read as the edit.
    pub edit: Option<String>,
    /// What the fields of a root and of its owned types must be (`fields = "public"`); `None`
    /// when nothing is checked.
    pub fields: Option<FieldsRule>,
    /// How an aggregate's tables are named (`[tables]`); `None` when the pack lays out none.
    pub tables: Option<TableConventions>,
}

/// `[tables]`: the names the rules give an aggregate's tables and columns, each a one-line
/// template over a fixed list of names, and the kinds of the columns the rules add.
///
/// Example: with `table = "{= name|snake|plural =}"` the type `Set` is the table `sets`; with
/// `column = "{= field =}{= suffix =}"` the reference `exercise` is the column `exercise_id`
/// when its kind's `suffix` cell is `_id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableConventions {
    /// A type's table, from `name` (the type's name).
    pub table: NameTemplate,
    /// A list of plain values' table, from `parent` (the holder's type) and `field`.
    pub list: NameTemplate,
    /// Every table's key column.
    pub id: NameTemplate,
    /// A child's column pointing at its parent, from `parent` (the parent table's type).
    pub parent: NameTemplate,
    /// A child's place in its list.
    pub position: NameTemplate,
    /// A field's column, from `field` and `suffix` (the kinds table's suffix cell of its kind).
    pub column: NameTemplate,
    /// An inlined value's column, from `field` (the holder's field) and `part` (the value's
    /// own column name).
    pub inline: NameTemplate,
    /// The column saying which variant an enum with data holds, from `field`: the holder's
    /// field for an enum inlined into it, the enum type's own name for an enum in its own
    /// table (`Load`; the template filters it).
    pub tag: NameTemplate,
    /// A variant's column of an enum with data, from `variant` (the variant's name, `Assisted`)
    /// and `part` (the column's name inside it).
    pub variant: NameTemplate,
    /// The one column of a list of plain values.
    pub value: NameTemplate,
    /// The column saying whether an optional value kept inline is there; `None` when the pack
    /// gives none.
    pub present: Option<PresenceRule>,
    /// The kinds table's column the tables screen shows beside a column; its key when `None`.
    pub shown: Option<String>,
    /// The filter a name the person gives must already be in (`names = "snake"`): a rename is
    /// refused unless the filter leaves it as it is.
    pub names: String,
    pub kinds: AddedKinds,
    /// The kinds table's column holding each kind's suffix (`model.toml`'s `kinds.suffix`).
    pub suffix_column: Option<String>,
    /// What an unreviewed judgement point takes (`judgement = "inline"` or `"table"`).
    pub judgement: Judgement,
    /// Which tables get the owner column (`owner_on = "root"` or `"every"`).
    pub owner_on: OwnerOn,
    /// The key of a table whose type has no id of its own (`child_key = "surrogate"`).
    pub child_key: ChildKey,
    /// Whether a list's child table keeps each row's place (`ordered_lists = true`).
    pub ordered_lists: ListOrder,
}

/// What `fields` asks of every field of a root and of its owned types.
///
/// Example: with `fields = "public"`, `pub reps: u32` is fine and `note: String` is a model
/// problem, because the pack's generated code reads and writes fields directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldsRule {
    /// Each is written with one of the language's `public` words.
    Public,
}

/// Which tables carry the owner column of a root that has an owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnerOn {
    /// Only the root's table: children are covered through it.
    Root,
    /// Every table of the aggregate.
    Every,
}

/// The key a table gets when its type has no id of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildKey {
    /// A column made for the purpose (`id`, role `surrogate`). The only one built so far;
    /// a key of the parent's and the position (`composite`) may come later.
    Surrogate,
}

/// Whether a list's child table has a position column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListOrder {
    ByPosition,
    Unordered,
}

/// The kinds of the columns the rules add, keys of the kinds table.
///
/// Example: `{ id = "ref", position = "int", variant = "text", owner = "user" }`: a key or a
/// reference column is a `ref`, a position an `int`, a simple enum's column a `text`, and the
/// owner column a `user` (a `ref` when `owner` is not given).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedKinds {
    pub id: String,
    pub position: String,
    pub variant: String,
    pub owner: String,
}

/// The pack's presence column, which an optional struct value kept inline gets: its name
/// (`present`, from `field`, the holder's field) and its kind (`kinds = { …, presence = … }`).
/// The two are given together or not at all.
///
/// Example: with `present = "{= field =}_present"` and `presence = "bool"`, a set's
/// `spare: Option<Weight>` kept inline gets the column `spare_present` of the kind `bool`, set
/// whenever the value is there, so a value whose own fields are all empty still reads back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresenceRule {
    pub name: NameTemplate,
    pub kind: String,
}

/// One naming template of `[tables]`, with the key it was given under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameTemplate {
    key: &'static str,
    text: String,
}

impl NameTemplate {
    /// The name the template writes for these values.
    ///
    /// Example: `{= parent|snake =}_id` with `parent = "Entry"` writes `entry_id`.
    pub fn written(&self, values: &[(&str, &str)]) -> Result<String, String> {
        fill(&self.text, values).map_err(|why| format!("[tables] {}: {why}", self.key))
    }

    /// The template as written.
    pub fn text(&self) -> &str {
        &self.text
    }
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
    /// The column holding the text a file brings a kind in with (an import line), empty for a
    /// kind that needs none. The engine never reads the text; it only sorts by it (see
    /// [`KindOrder`]).
    pub import_column: Option<String>,
}

/// The kinds of the kinds table in the order a file brings them in: by the text of their
/// import cell, byte by byte (the order a formatter sorts import lines in), then by key. A
/// kind with an empty import comes first; without an import column the order is the keys'.
///
/// Example: with `date = { import = "use time::Date;" }`, `user = { import = "use
/// crate::a::UserId;" }` and `text = { import = "" }`, the kinds `date`, `text`, `user` in use
/// come in the order `text`, `user`, `date`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KindOrder {
    /// Each kind's import text, by kind.
    imports: BTreeMap<String, String>,
}

impl KindOrder {
    /// The order the kinds table's rows give, by the import column when one is named.
    pub fn of(columns: &KindColumns, rows: &Rows) -> KindOrder {
        let imports = rows
            .iter()
            .map(|(kind, cells)| {
                let import = columns
                    .import_column
                    .as_ref()
                    .and_then(|column| cells.get(column))
                    .cloned()
                    .unwrap_or_default();
                (kind.clone(), import)
            })
            .collect();
        KindOrder { imports }
    }

    /// The kinds given, each once, empty ones left out, in this order. A kind the table lacks
    /// sorts as one with an empty import.
    ///
    /// Example: `used(["text", "", "date", "text"])` with no import column is `date`, `text`.
    pub fn used<'k>(&self, kinds: impl IntoIterator<Item = &'k str>) -> Vec<String> {
        let distinct: BTreeSet<&str> = kinds.into_iter().filter(|kind| !kind.is_empty()).collect();
        let mut ordered: Vec<&str> = distinct.into_iter().collect();
        ordered.sort_by_key(|kind| (self.import_of(kind), *kind));
        ordered.into_iter().map(str::to_string).collect()
    }

    fn import_of(&self, kind: &str) -> &str {
        self.imports.get(kind).map_or("", String::as_str)
    }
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
        constructor: optional_text(&table, "constructor")?,
        edit: optional_text(&table, "edit")?,
        fields: fields_rule(&table)?,
        tables: table_conventions(&table)?,
    })
}

impl ModelConventions {
    /// Checks the conventions against the lookup tables: the kinds table must be there, with
    /// the import column in every row when one is named, and `[tables]` must name its rows and
    /// its columns.
    pub fn check_against(&self, tables: &Tables) -> Result<(), String> {
        let Some(rows) = tables.rows(&self.kinds.table) else {
            return Err(format!(
                "kinds names the table `{}`, which {TABLES_FILE} does not have",
                self.kinds.table
            ));
        };
        if let Some(import) = &self.kinds.import_column
            && let Some((row, _)) = rows.iter().find(|(_, cells)| !cells.contains_key(import))
        {
            return Err(format!(
                "kinds: import = \"{import}\": row `{row}` of the kinds table has no `{import}` \
                 (write {import} = \"\" for a kind that needs none)"
            ));
        }
        match &self.tables {
            Some(conventions) => conventions.check_against(rows),
            None => Ok(()),
        }
    }
}

impl TableConventions {
    /// Each added kind is a row of the kinds table, and `shown` a column every row has.
    fn check_against(&self, rows: &crate::domain::tables::Rows) -> Result<(), String> {
        let added = [
            ("id", &self.kinds.id),
            ("position", &self.kinds.position),
            ("variant", &self.kinds.variant),
            ("owner", &self.kinds.owner),
        ]
        .into_iter()
        .chain(self.present.iter().map(|rule| ("presence", &rule.kind)));
        if let Some((key, kind)) = added
            .into_iter()
            .find(|(_, kind)| !rows.contains_key(*kind))
        {
            return Err(format!(
                "[tables] kinds: {key} = \"{kind}\" is not a row of the kinds table"
            ));
        }
        let Some(shown) = &self.shown else {
            return Ok(());
        };
        match rows.iter().find(|(_, cells)| !cells.contains_key(shown)) {
            Some((row, _)) => Err(format!(
                "[tables] shown = \"{shown}\": row `{row}` of the kinds table has no `{shown}`"
            )),
            None => Ok(()),
        }
    }
}

/// `fields`, when the file has it: only `"public"` is taken.
///
/// Example: `fields = "private"` is refused with "fields = \"private\": write fields =
/// \"public\", or leave fields out".
fn fields_rule(table: &Table) -> Result<Option<FieldsRule>, String> {
    match optional_text(table, "fields")?.as_deref() {
        None => Ok(None),
        Some("public") => Ok(Some(FieldsRule::Public)),
        Some(other) => Err(format!(
            "fields = \"{other}\": write fields = \"public\", or leave fields out"
        )),
    }
}

/// `[tables]`, when the file has one: every key known, every template using only its names
/// and filters that exist.
fn table_conventions(top: &Table) -> Result<Option<TableConventions>, String> {
    let Some(value) = top.get("tables") else {
        return Ok(None);
    };
    let Value::Table(table) = value else {
        return Err("tables: write a [tables] section".into());
    };
    let known: Vec<&str> = TABLE_TEMPLATES
        .iter()
        .map(|(key, _)| *key)
        .chain(TABLE_OTHER_KEYS.iter().copied())
        .collect();
    refuse_unknown(table, &known, "[tables] ")?;
    let template = |key: &'static str| name_template(table, key);
    Ok(Some(TableConventions {
        table: template("table")?,
        list: template("list")?,
        id: template("id")?,
        parent: template("parent")?,
        position: template("position")?,
        column: template("column")?,
        inline: template("inline")?,
        tag: template("tag")?,
        variant: template("variant")?,
        value: template("value")?,
        present: presence_rule(table)?,
        shown: optional_text(table, "shown").map_err(|why| format!("[tables] {why}"))?,
        names: names_form(table)?,
        kinds: added_kinds(table)?,
        suffix_column: suffix_column(top, &template("column")?)?,
        judgement: one_of(
            table,
            "judgement",
            &[("inline", Judgement::Inline), ("table", Judgement::Table)],
        )?,
        owner_on: one_of(
            table,
            "owner_on",
            &[("root", OwnerOn::Root), ("every", OwnerOn::Every)],
        )?,
        child_key: one_of(table, "child_key", &[("surrogate", ChildKey::Surrogate)])?,
        ordered_lists: match table.get("ordered_lists") {
            Some(Value::Boolean(true)) => ListOrder::ByPosition,
            Some(Value::Boolean(false)) => ListOrder::Unordered,
            Some(_) => return Err("[tables] ordered_lists: write true or false".into()),
            None => return Err("[tables] ordered_lists is missing: write true or false".into()),
        },
    }))
}

/// The presence column's name and kind, when `present` and `kinds.presence` are both given;
/// `None` when neither is, and refused when only one is.
fn presence_rule(table: &Table) -> Result<Option<PresenceRule>, String> {
    let kind = match table.get("kinds") {
        Some(Value::Table(kinds)) => {
            optional_text(kinds, "presence").map_err(|why| format!("[tables] kinds: {why}"))?
        }
        _ => None,
    };
    match (table.contains_key("present"), kind) {
        (true, Some(kind)) => Ok(Some(PresenceRule {
            name: name_template(table, "present")?,
            kind,
        })),
        (false, None) => Ok(None),
        (true, None) => Err(present_without_kind_text()),
        (false, Some(_)) => Err(kind_without_present_text()),
    }
}

fn present_without_kind_text() -> String {
    "[tables] present needs its kind: write kinds = { …, presence = \"…\" }".into()
}

fn kind_without_present_text() -> String {
    "[tables] kinds: presence needs the present rule: write present = \"…\"".into()
}

/// The filter a name the person gives must be in: required, and a filter that exists.
///
/// Example: `names = "shouty"` is refused with "[tables] names = \"shouty\": no filter of that
/// name".
fn names_form(table: &Table) -> Result<String, String> {
    let form = optional_text(table, "names")
        .map_err(|why| format!("[tables] {why}"))?
        .ok_or_else(|| {
            "[tables] names is missing: write the filter a name must already be in (snake, …)"
                .to_string()
        })?;
    match sorcerer_core::domain::name_forms::apply_filter(&form, "sample") {
        Ok(_) => Ok(form),
        Err(_) => Err(format!(
            "[tables] names = \"{form}\": no filter of that name"
        )),
    }
}

/// The kinds table's suffix column (`kinds = { …, suffix = "suffix" }`), which a `column`
/// template that uses `suffix` needs: without it every suffix would be empty.
fn suffix_column(top: &Table, column: &NameTemplate) -> Result<Option<String>, String> {
    let named = match top.get("kinds") {
        Some(Value::Table(kinds)) => optional_text(kinds, "suffix")?,
        _ => None,
    };
    let uses_suffix = pieces(column.text())
        .unwrap_or_default()
        .iter()
        .any(|piece| matches!(piece, Piece::Value { name, .. } if *name == "suffix"));
    match (uses_suffix, named) {
        (true, None) => Err(format!(
            "[tables] column = \"{}\" uses suffix: name the kinds table's suffix column with \
             kinds = {{ …, suffix = \"<column>\" }}",
            column.text()
        )),
        (_, named) => Ok(named),
    }
}

/// A `[tables]` key that is one of a few words, refused when missing or another word, with the
/// words it takes.
///
/// Example: `owner_on = "all"` is refused with "[tables] owner_on = \"all\": write root or
/// every".
fn one_of<T: Copy>(table: &Table, key: &str, words: &[(&str, T)]) -> Result<T, String> {
    let choices: Vec<&str> = words.iter().map(|(word, _)| *word).collect();
    let written = optional_text(table, key)
        .map_err(|why| format!("[tables] {why}"))?
        .ok_or_else(|| format!("[tables] {key} is missing: write {}", choices.join(" or ")))?;
    words
        .iter()
        .find(|(word, _)| *word == written)
        .map(|(_, value)| *value)
        .ok_or_else(|| {
            format!(
                "[tables] {key} = \"{written}\": write {}",
                choices.join(" or ")
            )
        })
}

/// One naming template, refused when it names something its key does not offer or uses a
/// filter that does not exist (tried on sample names).
///
/// Example: `table = "{= colour =}"` is refused with "[tables] table = \"{= colour =}\":
/// `colour` is not a name here; table may use name".
fn name_template(table: &Table, key: &'static str) -> Result<NameTemplate, String> {
    let text = required_text(table, key).map_err(|why| format!("[tables] {why}"))?;
    let allowed = TABLE_TEMPLATES
        .iter()
        .find(|(known, _)| *known == key)
        .map_or(&[][..], |(_, names)| *names);
    let place = format!("[tables] {key} = \"{text}\"");
    let used = pieces(&text).map_err(|why| format!("{place}: {why}"))?;
    for piece in &used {
        match piece {
            Piece::Value { name, .. } if !allowed.contains(name) => {
                return Err(format!(
                    "{place}: `{name}` is not a name here; {key} may use {}",
                    allowed_names_text(allowed)
                ));
            }
            Piece::Hole { name, .. } => {
                return Err(format!("{place}: the hole {name} has no place here"));
            }
            _ => {}
        }
    }
    let samples: Vec<(&str, &str)> = allowed.iter().map(|name| (*name, "Sample")).collect();
    fill(&text, &samples).map_err(|why| format!("{place}: {why}"))?;
    Ok(NameTemplate { key, text })
}

/// "name", "parent, field", or "no name".
fn allowed_names_text(allowed: &[&str]) -> String {
    match allowed.is_empty() {
        true => "no name".into(),
        false => allowed.join(", "),
    }
}

fn added_kinds(table: &Table) -> Result<AddedKinds, String> {
    let Some(Value::Table(kinds)) = table.get("kinds") else {
        return Err(
            "[tables] kinds is missing: write kinds = { id = \"…\", position = \"…\", variant = \"…\" }"
                .into(),
        );
    };
    refuse_unknown(kinds, ADDED_KINDS_KEYS, "[tables] kinds: ")?;
    let kind =
        |key: &str| required_text(kinds, key).map_err(|why| format!("[tables] kinds: {why}"));
    Ok(AddedKinds {
        id: kind("id")?,
        position: kind("position")?,
        variant: kind("variant")?,
        owner: kind("owner")?,
    })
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
        import_column: optional_text(kinds, "import")?,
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
