//! The record of one aggregate (design §6.8): a committed TOML file under
//! `.sorcerer/spellbook/records/`, one per aggregate, that remembers what the code cannot say:
//! the model's shape when a step last ran, the approved tables, and which step wrote which
//! files when. It never says what is done: the project does.
//!
//! ```toml
//! # Written by spellbook when a step runs for Workout. Commit it.
//! # It remembers what the code cannot say. The project, not this file, decides what is done.
//! root    = "Workout"
//! feature = "workouts"
//! shared  = false
//!
//! [shape]
//! lines = ["Entry.exercise: ExerciseId", "Entry.sets: Vec<Set>", …]
//!
//! [tables]
//! changes = ["Workout.entries.sets.weight=inline"]
//! [[tables.layout]]
//! name    = "workouts"
//! address = "Workout"
//! columns = [{ name = "id", address = "Workout#id", kind = "ref", role = "id" }, …]
//!
//! [steps.persistence]
//! at    = "2026-11-30T19:02:11-05:00"
//! files = ["migrations/20261130190211_create_workouts.sql", …]
//!
//! [choices.methods]                # a remembered picks input: the items left unticked
//! left_out = ["rename"]
//! [choices.writes]                 # a remembered plain input: its value
//! value = "any-signed-in"
//!
//! [checks.aggregate.persistence]
//! result  = "passed"
//! at      = "2026-12-01T06:12:03+00:00"
//! command = ["cargo", "test", "--lib", "features::workouts::adapters"]
//! covers  = "sha256:…"
//! files   = ["src/features/workouts/domain/workout.rs", …]
//! each    = { "src/features/workouts/domain/workout.rs" = "sha256:…", … }
//! ```
//!
//! `shared` (written after `feature`) is copied from the model on every write. A check's result
//! is kept by sequence and generator, with the command that ran and the fingerprint of the
//! files it covered (`covers`): the status counts it only for that same command and while the
//! files still give that fingerprint, so the record alone never makes a step done. `each` keeps
//! every covered file's own fingerprint, so when `covers` no longer matches the checklist can
//! name the file that changed. A record written before `each` existed has none, and still
//! reads.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use sorcerer_core::domain::name_forms::apply_filter;

use crate::domain::aggregate::{Aggregate, ModelForm, Presence, SharedTarget};
use crate::domain::file_shape::VariantData;
use crate::domain::table_changes::{TableChanges, changes_stop_text};
use crate::domain::table_layout::{OtherRecord, TableLayout};

/// The folder under `.sorcerer/spellbook/` that holds the records.
pub const RECORDS_DIR: &str = "records";

/// Where an aggregate's record is, from the project's root.
///
/// Example: `record_path("workouts", "Workout")` is
/// `.sorcerer/spellbook/records/workouts.workout.toml`.
pub fn record_path(feature: &str, root: &str) -> String {
    let stem = apply_filter("snake", root).unwrap_or_else(|_| root.to_lowercase());
    format!(".sorcerer/spellbook/{RECORDS_DIR}/{feature}.{stem}.toml")
}

/// Whether a path from the project's root is an aggregate's record: a `.toml` file right in
/// `.sorcerer/spellbook/records/`, named plainly (no `..`, no folder below).
///
/// Example: `.sorcerer/spellbook/records/workouts.workout.toml` is; `.sorcerer/state/x.toml`
/// and `.sorcerer/spellbook/records/../config.toml` are not.
pub fn is_a_record_path(path: &std::path::Path) -> bool {
    use std::path::Component;
    let parts: Vec<Component> = path.components().collect();
    let named =
        |at: usize, name: &str| matches!(parts.get(at), Some(Component::Normal(n)) if *n == name);
    let file_is_toml = match parts.get(3) {
        Some(Component::Normal(file)) => file.to_string_lossy().ends_with(".toml"),
        _ => false,
    };
    parts.len() == 4
        && named(0, ".sorcerer")
        && named(1, "spellbook")
        && named(2, RECORDS_DIR)
        && file_is_toml
}

/// One aggregate's record.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AggregateRecord {
    pub root: String,
    pub feature: String,
    pub shape: ShapeLines,
    #[serde(default)]
    pub tables: Option<ApprovedTables>,
    #[serde(default)]
    pub steps: BTreeMap<String, StepRun>,
    /// Whether the root is shared (has no owner), as the model said at the last write: what a
    /// rule's `except_written_for = "shared"` reads, confirmed against the model now. A record
    /// from before has none.
    #[serde(default)]
    pub shared: Option<bool>,
    /// Each step's last check, by its sequence, then its key (its generator, or the id of a step
    /// done by hand).
    #[serde(default)]
    pub checks: ChecksBySequence,
    /// The values remembered for inputs with `remember = true`, by input name.
    #[serde(default)]
    pub choices: BTreeMap<String, Choice>,
}

/// What the record keeps of one remembered input: a plain input's `value`, or the items a
/// picks input left unticked (`left_out`), so the next run starts from them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub left_out: Vec<String>,
}

/// The last check of each step, by the sequence's id, then the step's key (its generator, or the
/// id of a step done by hand): `checks["aggregate"]["persistence"]`,
/// `checks["aggregate"]["domain-model"]`. Two sequences that share a generator keep a result
/// each.
pub type ChecksBySequence = BTreeMap<String, BTreeMap<String, CheckRun>>;

/// A step's last check: how it ended, when (RFC 3339), the command that ran (filled, one
/// argument each), and the fingerprint of the files it covered then, with those files and each
/// one's own fingerprint.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckRun {
    pub result: CheckResult,
    pub at: String,
    pub command: Vec<String>,
    /// `sha256:` and 64 hex digits (see `fingerprint_files`).
    pub covers: String,
    #[serde(default)]
    pub files: Vec<String>,
    /// Each covered file's own fingerprint, by its path: `"src/…/workout.rs" = "sha256:…"`.
    /// Empty in a record written before it was kept.
    #[serde(default)]
    pub each: BTreeMap<String, String>,
}

/// How a check ended: its command exited with success, or not (a timeout is a failure).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckResult {
    Passed,
    Failed,
}

impl CheckResult {
    /// `passed` or `failed`, as the record writes it.
    pub fn word(self) -> &'static str {
        match self {
            CheckResult::Passed => "passed",
            CheckResult::Failed => "failed",
        }
    }
}

/// The model as one sorted line per field (`Set.reps: u32`) and per variant (`Unit.Kg`,
/// `Load.Added.kg: f64`): readable in a diff, compared as a whole.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShapeLines {
    pub lines: Vec<String>,
}

/// The tables a step approved: the changes the person made, and the tables in full.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovedTables {
    #[serde(default)]
    pub changes: Vec<String>,
    #[serde(default)]
    pub layout: Vec<ApprovedTable>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovedTable {
    pub name: String,
    pub address: String,
    pub columns: Vec<ApprovedColumn>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovedColumn {
    pub name: String,
    pub address: String,
    pub kind: String,
    /// Written only when true.
    #[serde(default)]
    pub nullable: bool,
    pub role: String,
}

/// When a step last ran for the aggregate (an RFC 3339 time) and the files it created.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepRun {
    pub at: String,
    #[serde(default)]
    pub files: Vec<String>,
}

/// Whether a record was written for the model as it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordAge {
    Current,
    /// The shape changed since; `what_changed` says how (`Set gained rpe, Entry lost notes`).
    Stale {
        what_changed: String,
    },
}

/// A record that cannot be read: the file (from the project's root) and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordProblem {
    pub file: String,
    pub why: String,
}

impl RecordProblem {
    /// The problem, said of this file.
    pub fn in_file(self, file: &str) -> RecordProblem {
        RecordProblem {
            file: file.to_string(),
            ..self
        }
    }
}

/// "`.sorcerer/spellbook/records/workouts.workout.toml: unknown field `colour`, …`".
pub fn record_problem_text(problem: &RecordProblem) -> String {
    match problem.file.is_empty() {
        true => problem.why.clone(),
        false => format!("{}: {}", problem.file, problem.why),
    }
}

impl AggregateRecord {
    /// Reads the record in the file at `path` (from the project's root): it must read (see
    /// [`AggregateRecord::read`]), its `[tables] changes` must each be `address=value` with
    /// each address once, and its `root` and `feature` must be the ones its file is named for,
    /// so a copied record never speaks for another aggregate.
    ///
    /// Example: `workouts.workout.toml` saying `root = "Exercise"` is refused with "it says root
    /// = \"Exercise\", feature = \"workouts\", whose record is …/workouts.exercise.toml: was it
    /// copied? Fix it or delete it".
    pub fn read_file(path: &str, text: &str) -> Result<AggregateRecord, RecordProblem> {
        let problem = |why: String| RecordProblem {
            file: path.to_string(),
            why,
        };
        let record = AggregateRecord::read(text).map_err(|found| found.in_file(path))?;
        let changes: Vec<&str> = record
            .tables
            .iter()
            .flat_map(|approved| approved.changes.iter().map(String::as_str))
            .collect();
        TableChanges::of_pairs(&changes)
            .map_err(|stop| problem(format!("[tables] changes: {}", changes_stop_text(&stop))))?;
        let named_for = record_path(&record.feature, &record.root);
        if named_for != path {
            return Err(problem(misnamed_record_text(&record, &named_for)));
        }
        Ok(record)
    }

    /// Reads a record, refusing any key it does not know, at any depth.
    pub fn read(text: &str) -> Result<AggregateRecord, RecordProblem> {
        toml::from_str(text).map_err(|e| RecordProblem {
            file: String::new(),
            why: e.message().trim().to_string(),
        })
    }

    /// The record as its file holds it, in a stable order, after its header.
    pub fn written(&self) -> String {
        [
            self.head_text(),
            shape_text(&self.shape),
            self.tables.as_ref().map(tables_text).unwrap_or_default(),
            steps_text(&self.steps),
            choices_text(&self.choices),
            checks_text(&self.checks),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
    }

    fn head_text(&self) -> String {
        format!(
            "# Written by spellbook when a step runs for {}. Commit it.\n\
             # It remembers what the code cannot say. The project, not this file, decides what is done.\n\
             root    = {}\n\
             feature = {}\n{}",
            self.root,
            quoted(&self.root),
            quoted(&self.feature),
            self.shared
                .map(|shared| format!("shared  = {shared}\n"))
                .unwrap_or_default()
        )
    }

    /// A new record for the aggregate: its root, its feature and the model's shape, nothing
    /// else yet.
    pub fn new_for(aggregate: &Aggregate) -> AggregateRecord {
        AggregateRecord {
            root: aggregate.name.clone(),
            feature: aggregate.feature.clone(),
            shape: ShapeLines::of(aggregate),
            tables: None,
            steps: Default::default(),
            shared: Some(aggregate.sharing == SharedTarget::Yes),
            checks: Default::default(),
            choices: BTreeMap::new(),
        }
    }

    /// The last check of the step with this key (its generator, or its id when done by hand)
    /// in this sequence, when it ran.
    pub fn check_of(&self, sequence: &str, key: &str) -> Option<&CheckRun> {
        self.checks.get(sequence)?.get(key)
    }

    /// The record with this check kept for the step with this key (its generator, or its id
    /// when done by hand) in this sequence, in place of the one before.
    pub fn with_check(self, sequence: &str, key: &str, run: CheckRun) -> AggregateRecord {
        let mut checks = self.checks;
        checks
            .entry(sequence.to_string())
            .or_default()
            .insert(key.to_string(), run);
        AggregateRecord { checks, ..self }
    }

    /// Whether the record's shape is the model's now, and if not what changed.
    pub fn age(&self, now: &Aggregate) -> RecordAge {
        let what_changed = self.shape.changes_to(&ShapeLines::of(now));
        match what_changed.is_empty() {
            true => RecordAge::Current,
            false => RecordAge::Stale {
                what_changed: what_changed.join(", "),
            },
        }
    }

    /// What another aggregate's proposal needs of this record: its root table and every table
    /// name (none when it has no tables).
    pub fn other_record(&self, path: &str) -> OtherRecord {
        let tables: Vec<String> = self
            .tables
            .iter()
            .flat_map(|approved| approved.layout.iter().map(|table| table.name.clone()))
            .collect();
        let root_key = self
            .tables
            .iter()
            .flat_map(|approved| approved.layout.first())
            .flat_map(|table| &table.columns)
            .find(|column| column.role == "id" || column.role == "surrogate")
            .map(|column| column.name.clone())
            .unwrap_or_default();
        OtherRecord {
            path: path.to_string(),
            root: self.root.clone(),
            feature: self.feature.clone(),
            tables,
            root_key,
        }
    }

    /// The approved changes, as the proposal reads them, marked as the record's.
    pub fn changes(&self) -> TableChanges {
        let pairs: Vec<&str> = self
            .tables
            .iter()
            .flat_map(|approved| approved.changes.iter().map(String::as_str))
            .collect();
        // `read_file` refused a record whose changes do not read.
        TableChanges::of_pairs(&pairs)
            .unwrap_or_default()
            .from_the_record()
    }
}

impl ShapeLines {
    /// The aggregate's shape: a line per field of every type, and per variant of every enum,
    /// sorted.
    ///
    /// Example: `Set { reps: u32, weight: Weight }` gives `Set.reps: u32` and
    /// `Set.weight: Weight`; `enum Unit { Kg, Lb }` gives `Unit.Kg` and `Unit.Lb`.
    pub fn of(aggregate: &Aggregate) -> ShapeLines {
        let lines: BTreeSet<String> = aggregate
            .types
            .iter()
            .flat_map(|found| {
                let fields = found.fields.iter().map(|field| {
                    format!("{}.{}: {}", found.name, field.name, field.type_text.written)
                });
                let variants: Vec<String> = match &found.form {
                    ModelForm::Struct => Vec::new(),
                    ModelForm::Enum(variants) => variants
                        .iter()
                        .flat_map(|variant| match variant.data {
                            VariantData::None => vec![format!("{}.{}", found.name, variant.name)],
                            VariantData::Fields => variant
                                .fields
                                .iter()
                                .map(|field| {
                                    format!(
                                        "{}.{}.{}: {}",
                                        found.name,
                                        variant.name,
                                        field.name,
                                        field.type_text.written
                                    )
                                })
                                .collect(),
                        })
                        .collect(),
                };
                fields.chain(variants).collect::<Vec<_>>()
            })
            .collect();
        ShapeLines {
            lines: lines.into_iter().collect(),
        }
    }

    /// What changed from these lines to `now`, by member in order: `Set gained rpe`,
    /// `Set.reps is now i64`, `Workout lost notes`. Empty when nothing did.
    fn changes_to(&self, now: &ShapeLines) -> Vec<String> {
        let before = members(&self.lines);
        let after = members(&now.lines);
        let keys: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
        keys.into_iter()
            .filter_map(|key| match (before.get(key), after.get(key)) {
                (Some(was), Some(is)) if was != is => Some(format!("{key} is now {is}")),
                (Some(_), Some(_)) => None,
                (None, Some(_)) => Some(member_change_text(key, "gained")),
                (Some(_), None) => Some(member_change_text(key, "lost")),
                (None, None) => None,
            })
            .collect()
    }
}

/// Each line's member (`Set.reps`) and its type (`u32`, empty for a bare variant).
fn members(lines: &[String]) -> BTreeMap<String, String> {
    lines
        .iter()
        .map(|line| match line.split_once(": ") {
            Some((member, type_text)) => (member.to_string(), type_text.to_string()),
            None => (line.clone(), String::new()),
        })
        .collect()
}

/// `Set gained rpe`: the type, the word, the rest of the member.
fn member_change_text(member: &str, word: &str) -> String {
    match member.split_once('.') {
        Some((type_name, rest)) => format!("{type_name} {word} {rest}"),
        None => format!("{member} {word}"),
    }
}

impl ApprovedTables {
    /// The tables a layout holds, with the changes that made it.
    pub fn of(layout: &TableLayout, changes: &TableChanges) -> ApprovedTables {
        ApprovedTables {
            changes: changes.pairs(),
            layout: layout
                .tables
                .iter()
                .map(|table| ApprovedTable {
                    name: table.name.clone(),
                    address: table.address.clone(),
                    columns: table
                        .columns
                        .iter()
                        .map(|column| ApprovedColumn {
                            name: column.name.clone(),
                            address: column.address.clone(),
                            kind: column.kind.clone(),
                            nullable: column.presence == Presence::Optional,
                            role: column.role.word().to_string(),
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}

fn shape_text(shape: &ShapeLines) -> String {
    format!("[shape]\nlines = {}", list_text(&shape.lines))
}

fn tables_text(tables: &ApprovedTables) -> String {
    let head = format!("[tables]\nchanges = {}", inline_list_text(&tables.changes));
    let layout: Vec<String> = tables
        .layout
        .iter()
        .map(|table| {
            let columns: Vec<String> = table.columns.iter().map(column_text).collect();
            format!(
                "[[tables.layout]]\nname    = {}\naddress = {}\ncolumns = [\n{}]\n",
                quoted(&table.name),
                quoted(&table.address),
                columns.concat()
            )
        })
        .collect();
    [head, layout.join("\n")].join("\n")
}

/// `  { name = "notes", address = "Workout.notes", kind = "text", nullable = true, role = "value" },`
fn column_text(column: &ApprovedColumn) -> String {
    let nullable = match column.nullable {
        true => ", nullable = true",
        false => "",
    };
    format!(
        "  {{ name = {}, address = {}, kind = {}{nullable}, role = {} }},\n",
        quoted(&column.name),
        quoted(&column.address),
        quoted(&column.kind),
        quoted(&column.role)
    )
}

fn steps_text(steps: &BTreeMap<String, StepRun>) -> String {
    steps
        .iter()
        .map(|(step, run)| {
            format!(
                "[steps.{step}]\nat    = {}\nfiles = {}",
                quoted(&run.at),
                list_text(&run.files)
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `[choices.<input>]` per remembered input, by name: `value` for a plain input, `left_out`
/// for a picks input.
fn choices_text(choices: &BTreeMap<String, Choice>) -> String {
    choices
        .iter()
        .map(|(input, choice)| {
            let value = choice
                .value
                .as_ref()
                .map(|value| format!("value = {}\n", quoted(value)))
                .unwrap_or_default();
            let left_out = match (&choice.value, choice.left_out.is_empty()) {
                (Some(_), true) => String::new(),
                _ => format!("left_out = {}", inline_list_text(&choice.left_out)),
            };
            format!("[choices.{input}]\n{value}{left_out}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn checks_text(checks: &ChecksBySequence) -> String {
    checks
        .iter()
        .flat_map(|(sequence, runs)| {
            runs.iter().map(move |(generator, run)| {
                format!(
                    "[checks.{sequence}.{generator}]\nresult  = {}\nat      = {}\n\
                     command = {}covers  = {}\nfiles   = {}{}",
                    quoted(run.result.word()),
                    quoted(&run.at),
                    inline_list_text(&run.command),
                    quoted(&run.covers),
                    list_text(&run.files),
                    each_text(&run.each)
                )
            })
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `each    = { "a.rs" = "sha256:…", … }` on one line (TOML keeps an inline table on one
/// line); nothing for a run with none, so an old record is written back as it was.
fn each_text(each: &BTreeMap<String, String>) -> String {
    if each.is_empty() {
        return String::new();
    }
    let pairs: Vec<String> = each
        .iter()
        .map(|(path, fingerprint)| format!("{} = {}", quoted(path), quoted(fingerprint)))
        .collect();
    format!("each    = {{ {} }}\n", pairs.join(", "))
}

/// A list one item per line, each ending in a comma: `[\n  "a",\n]\n`; `[]` when empty.
fn list_text(items: &[String]) -> String {
    match items.is_empty() {
        true => "[]\n".into(),
        false => {
            let lines: String = items
                .iter()
                .map(|item| format!("  {},\n", quoted(item)))
                .collect();
            format!("[\n{lines}]\n")
        }
    }
}

/// A list on one line: `["a", "b"]`.
fn inline_list_text(items: &[String]) -> String {
    let quoted: Vec<String> = items.iter().map(|item| quoted(item)).collect();
    format!("[{}]\n", quoted.join(", "))
}

/// Text as a TOML string, escaped.
fn quoted(text: &str) -> String {
    toml::Value::String(text.to_string()).to_string()
}

fn misnamed_record_text(record: &AggregateRecord, named_for: &str) -> String {
    format!(
        "it says root = \"{}\", feature = \"{}\", whose record is {named_for}: was it copied? \
         Fix it or delete it",
        record.root, record.feature
    )
}
