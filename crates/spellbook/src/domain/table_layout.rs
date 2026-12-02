//! An aggregate's tables, laid out by rule from the model and the pack's `[tables]` conventions,
//! with the person's changes applied. No SQL is here: a column's type is a kind, and the pack's
//! templates turn the kind into a column type through the kinds table.
//!
//! The rules (`table_rules`): the root and each owned list of a type in the file get a table,
//! parent first. A table has its key (`id`: the type's own id, or a surrogate), a child its
//! parent column and, in a list, its position; the root its owner column. A value is a column
//! of its kind, a reference a column pointing at its root's table, a simple enum a column of the
//! `variant` kind, a list of plain values a child table of one `value` column.
//!
//! Two rows need judgement: an owned single value type (`weight: Weight`) and an enum with
//! data. Each is inlined into its holder's table by default (`weight_value`, `weight_unit`) or,
//! when the person chooses, given its own table.
//!
//! Every row has an address from the model, so a change survives renaming a table: a table's
//! address is the path of fields from the root (`Workout.entries.sets`), a column's its field's
//! path (`Workout.entries.sets.reps`, `Workout.entries.sets.weight.value`), and a column the
//! rules add is its table's address with `#id`, `#parent`, `#position`, `#owner`, `#value` or
//! `#tag` or `#presence` (`Workout.entries#parent`).

use std::collections::BTreeMap;

use crate::domain::aggregate::{Aggregate, Held, Presence};
use crate::domain::inputs::LayoutFix;
use crate::domain::model_conventions::{KindOrder, TableConventions};
use crate::domain::table_changes::{ChangeOrigin, TableChanges};
use crate::domain::table_rules::tables_by_rule;
use crate::domain::tables::Rows;

/// An aggregate's tables, parent first, the root's table first. Only [`TableLayout::propose`]
/// makes one, so a template never sees tables that broke the rules or a change that was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableLayout {
    /// The root's name.
    pub root: String,
    pub sharing: Sharing,
    pub tables: Vec<LaidTable>,
    /// Every judgement point met, in the order its table was laid out.
    pub judgements: Vec<JudgementPoint>,
    /// The word the screen shows for each kind (the kinds table's `shown` column), by kind.
    pub kind_words: BTreeMap<String, String>,
    /// The name the rules gave each table and column, by address, before any rename: what an
    /// editor puts back when a rename is undone.
    pub proposed: BTreeMap<String, String>,
    /// The order the kinds table gives its kinds in: the aggregate's (see [`KindOrder`]).
    pub kind_order: KindOrder,
}

/// Whether the root is one person's (it has an owner column) or shared by everyone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sharing {
    OnePersons,
    Shared,
}

/// One table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaidTable {
    pub name: String,
    pub address: String,
    /// The model type a row holds; empty for a list of plain values.
    pub type_name: String,
    /// The table this one's rows belong to (its column with the role `parent` says which);
    /// `None` for the root's.
    pub parent: Option<TableRef>,
    /// `Many` when the rows are a list in order (the table has a position column).
    pub held: Held,
    /// 0 for the root's table, 1 for its children's, and so on.
    pub depth: usize,
    /// The path of the field of the parent table's type that this table holds (`entries`,
    /// `weight`, `extra.tags`); empty for the root's table.
    pub field: String,
    /// Where that field sits in the parent table's type; empty for the root's table.
    pub spot: FieldSpot,
    pub columns: Vec<Column>,
    pub status: RowStatus,
}

impl TableLayout {
    /// The name of the key column a parent, reference or owner column points at: the key of
    /// the table of this layout it points at, as renamed, or the other root's key; empty for a
    /// column that points at no table.
    ///
    /// Example: with `Exercise#id=exercise_key` approved in Exercise's record, Workout's
    /// `exercise_id` points at `exercises (exercise_key)`.
    pub fn target_column_of(&self, column: &Column) -> String {
        match &column.target {
            Some(TableRef::Here { address, .. }) => self
                .table_at(address)
                .map(LaidTable::key_column)
                .unwrap_or_default()
                .to_string(),
            Some(TableRef::Elsewhere { .. }) => column.target_key.clone(),
            None => String::new(),
        }
    }
}

impl LaidTable {
    /// The name of the table's key column: the type's own id or a surrogate.
    pub fn key_column(&self) -> &str {
        self.key().map_or("", |column| column.name.as_str())
    }

    /// The column a row is found by: the type's own id, or the key the rules add to a child
    /// with none; `None` when the table has neither.
    pub fn key(&self) -> Option<&Column> {
        self.columns
            .iter()
            .find(|column| matches!(column.role, ColumnRole::Id | ColumnRole::Surrogate))
    }

    /// The name of the column that says which parent row a row belongs to; empty for the
    /// root's table.
    pub fn parent_column(&self) -> &str {
        self.column_with(ColumnRole::Parent)
    }

    /// The name of the column that keeps a row's place in its list; empty when there is none
    /// (the root's table, a table of one value, or lists the pack does not keep in order).
    pub fn position_column(&self) -> &str {
        self.column_with(ColumnRole::Position)
    }

    fn column_with(&self, role: ColumnRole) -> &str {
        self.columns
            .iter()
            .find(|column| column.role == role)
            .map_or("", |column| column.name.as_str())
    }
}

/// A table a column points at: one of this layout's, by address (its name follows a rename),
/// or another's, by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableRef {
    Here { address: String, name: String },
    Elsewhere { name: String },
}

impl TableRef {
    pub fn name(&self) -> &str {
        match self {
            TableRef::Here { name, .. } | TableRef::Elsewhere { name } => name,
        }
    }
}

/// One column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub address: String,
    /// A key of the kinds table.
    pub kind: String,
    /// `Optional` when the column may be empty (optional).
    pub presence: Presence,
    pub role: ColumnRole,
    /// The field path inside the table's type (`reps`, `weight.value`, `load.Added.kg`); empty
    /// for a column the rules add.
    pub field: String,
    /// The table a parent, reference or owner column points at.
    pub target: Option<TableRef>,
    /// The type of the model field the column holds, as the code writes it without its
    /// wrappers (`ExerciseId`, `u32`); empty for a column the rules add.
    pub core: String,
    /// The root a reference or owner column refers to (`Exercise`); empty for any other.
    pub refers_to: String,
    /// The key column of another root's table a reference or owner column points at (its
    /// record's, else the `id` convention's); empty otherwise. A column pointing at a table of
    /// this layout reads that table's key as renamed ([`TableLayout::target_column_of`]).
    pub target_key: String,
    /// Where the column's field sits in the table's type: the inlined value and the variant
    /// around it, and its own name.
    pub spot: FieldSpot,
    pub status: RowStatus,
}

/// Where a model field sits in the type of the table that holds it, beyond its path: the
/// innermost inlined value around it, the enum variant it is in, its own name, and whether it
/// is itself written optional. A mapping between a value and its rows matches columns to
/// fields by these, with no path to take apart.
///
/// Example: in `sets`, the column of `load.Assisted.note` (`note: Option<String>` in the
/// variant `Assisted` of the inlined enum `load`) is inlined by `Workout.entries.sets.load`, in
/// the variant `Assisted`, with the part `note`, optional. Its column is nullable for two
/// reasons (the variant and the field), and only the second is the field's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldSpot {
    /// The judgement point of the innermost inlined value holding the field, by address;
    /// `None` for a field of the table's own type.
    pub inlined_by: Option<String>,
    /// The enum variant holding the field (`Added`); empty when it is in none.
    pub variant: String,
    /// The field's own name in its struct or variant (`kg`); empty for what holds no field of
    /// its own (a column the rules add, a tag, a list's value).
    pub part: String,
    /// `Optional` when the field itself is written optional, whatever holds it.
    pub presence: Presence,
}

impl FieldSpot {
    /// The spot of what holds no field of its own: no inlined value, no variant, no part.
    pub fn none() -> FieldSpot {
        FieldSpot {
            inlined_by: None,
            variant: String::new(),
            part: String::new(),
            presence: Presence::Always,
        }
    }
}

/// What a column is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnRole {
    /// The type's own id.
    Id,
    /// A key made for a type with no id of its own.
    Surrogate,
    Parent,
    Position,
    Owner,
    Value,
    Reference,
    /// A simple enum's variant, by name.
    Variant,
    /// Which variant an enum with data holds.
    Tag,
    /// Whether an optional value kept inline is there.
    Presence,
}

impl ColumnRole {
    /// The word templates and the screen read.
    pub fn word(self) -> &'static str {
        match self {
            ColumnRole::Id => "id",
            ColumnRole::Surrogate => "surrogate",
            ColumnRole::Parent => "parent",
            ColumnRole::Position => "position",
            ColumnRole::Owner => "owner",
            ColumnRole::Value => "value",
            ColumnRole::Reference => "reference",
            ColumnRole::Variant => "variant",
            ColumnRole::Tag => "tag",
            ColumnRole::Presence => "presence",
        }
    }
}

/// A row that needs judgement: an owned single value type or an enum with data, and what was
/// chosen for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JudgementPoint {
    /// The field's path from the root (`Workout.entries.sets.weight`).
    pub address: String,
    /// The field's path inside the holder table's type (`weight`).
    pub field: String,
    pub type_name: String,
    /// Where the field sits in the holder's type; its `inlined_by` is the point of the value
    /// around it (`Workout.entries.sets.extra` for `extra.inner`), and its `presence` says
    /// whether the field is written optional.
    pub spot: FieldSpot,
    /// `Optional` when the value's columns may all be empty: it, a value around it, or the
    /// variant holding it may be absent.
    pub columns_presence: Presence,
    /// The address of the table that holds the field.
    pub holder: String,
    pub choice: Judgement,
    pub status: RowStatus,
}

/// What follows a judgement point's address to make the address of the table it gives when it
/// is `table`, so the choice and the table's name are two changes.
pub const JUDGED_TABLE: &str = "#table";

/// The address of the table a judgement point gives.
///
/// Example: `Workout.entries.sets.weight` gives `Workout.entries.sets.weight#table`, renamed by
/// `Workout.entries.sets.weight#table=set_weights` beside `Workout.entries.sets.weight=table`.
pub fn judged_table_address(point: &str) -> String {
    format!("{point}{JUDGED_TABLE}")
}

/// Inline columns in the holder's table, or a table of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Judgement {
    Inline,
    Table,
}

impl Judgement {
    /// The judgement a change's value names: `inline` or `table`.
    pub fn named(value: &str) -> Option<Judgement> {
        match value {
            "inline" => Some(Judgement::Inline),
            "table" => Some(Judgement::Table),
            _ => None,
        }
    }

    /// The choice as a change's value writes it: `inline` or `table`.
    pub fn word(self) -> &'static str {
        match self {
            Judgement::Inline => "inline",
            Judgement::Table => "table",
        }
    }

    /// The other choice.
    pub fn other(self) -> Judgement {
        match self {
            Judgement::Inline => Judgement::Table,
            Judgement::Table => Judgement::Inline,
        }
    }
}

/// How a row came to be as it is, worked out on every proposal and never stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowStatus {
    /// As the rules made it.
    Rule,
    /// A judgement point left at its default.
    NotReviewed { alternative: Judgement },
    /// A judgement the person picked, even the default.
    Chosen,
    /// A name the person changed.
    Renamed,
    /// A change read from the record, not given now.
    FromRecord,
}

/// The tables other aggregates' records hold: names this layout may not take, and where a
/// reference to another root points.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OtherTables {
    records: Vec<OtherRecord>,
}

/// One other aggregate's record, as far as the layout needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtherRecord {
    /// The record's path from the project's root.
    pub path: String,
    pub root: String,
    pub feature: String,
    /// Every table the record approved, the root's first; none when no step approved tables.
    pub tables: Vec<String>,
    /// The name of the root table's key column as approved (`id`, or a rename such as
    /// `tag_key`); empty when no step approved tables.
    pub root_key: String,
}

impl OtherTables {
    pub fn of(records: Vec<OtherRecord>) -> OtherTables {
        OtherTables { records }
    }

    /// The table of another root, in this feature when one is given, when its record approved
    /// tables; a record that holds no tables (only another step's run) says nothing, so the
    /// `table` convention names it.
    pub fn root_table_of(&self, root: &str, feature: Option<&str>) -> Option<&str> {
        self.records
            .iter()
            .filter(|record| record.root == root)
            .filter(|record| feature.is_none_or(|feature| record.feature == feature))
            .find_map(|record| record.tables.first())
            .map(String::as_str)
    }

    /// The key column of another root's table, in this feature when one is given, when its
    /// record approved tables; `None` leaves it to the `id` convention.
    pub fn root_key_of(&self, root: &str, feature: Option<&str>) -> Option<&str> {
        self.records
            .iter()
            .filter(|record| record.root == root)
            .filter(|record| feature.is_none_or(|feature| record.feature == feature))
            .find(|record| !record.root_key.is_empty())
            .map(|record| record.root_key.as_str())
    }

    /// The record that holds a table of this name.
    pub fn holding(&self, table: &str) -> Option<&OtherRecord> {
        self.records
            .iter()
            .find(|record| record.tables.iter().any(|name| name == table))
    }
}

/// Why no layout is proposed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutStop {
    /// A reference to a root whose repository is not written yet.
    NotStored { address: String, target: String },
    /// A reference to a root no file holds.
    NotWritten { address: String, target: String },
    /// The fields the model did not understand, or a reference it could not settle: each with
    /// its address and why, in field order. All are named at once so one run shows every fix.
    NotUnderstood { fields: Vec<(String, String)> },
    /// A shape the rules do not lay out.
    NotLaidOut { address: String, why: String },
    /// A `[tables]` template that could not be filled.
    Convention { why: String },
    /// A change whose address no row has.
    UnknownAddress { address: String, rows: Vec<String> },
    /// A judgement point given a value that is neither a choice nor (for its own table) a name.
    BadChoice {
        address: String,
        value: String,
        field: String,
    },
    /// `inline` or `table` given to a row that is not a judgement point.
    NotAJudgement { address: String, value: String },
    /// A name given that the pack's `names` filter would change.
    NotInForm {
        address: String,
        name: String,
        form: String,
    },
    /// Two tables with one name.
    TableTwice(Box<NameTwice>),
    /// Two columns of one table with one name.
    ColumnTwice(Box<NameTwice>),
    /// A table name another aggregate's record holds.
    TakenElsewhere(Box<TakenElsewhere>),
}

/// One name on two rows: the change that gave it (when one did), the table the columns are in
/// (empty for tables), and the two rows, the renamed one first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameTwice {
    pub change: Option<String>,
    pub table: String,
    pub name: String,
    pub addresses: [String; 2],
}

/// A table whose name another aggregate's record holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakenElsewhere {
    pub change: Option<String>,
    pub address: String,
    pub name: String,
    pub root: String,
    pub record: String,
}

impl LayoutStop {
    /// A field the model did not understand: the stop for one field.
    pub fn not_understood(address: String, why: String) -> LayoutStop {
        LayoutStop::NotUnderstood {
            fields: vec![(address, why)],
        }
    }

    /// This stop with a later one beside it. Two fields not understood become one stop naming
    /// both; any other pair keeps the earlier stop.
    pub fn and_also(self, later: LayoutStop) -> LayoutStop {
        match (self, later) {
            (
                LayoutStop::NotUnderstood { mut fields },
                LayoutStop::NotUnderstood { fields: more },
            ) => {
                fields.extend(more);
                LayoutStop::NotUnderstood { fields }
            }
            (earlier, _) => earlier,
        }
    }

    /// Who can mend this stop: another set of changes, or only the project's code or
    /// conventions.
    pub fn fix(&self) -> LayoutFix {
        match self {
            LayoutStop::NotStored { .. }
            | LayoutStop::NotWritten { .. }
            | LayoutStop::NotUnderstood { .. }
            | LayoutStop::NotLaidOut { .. }
            | LayoutStop::Convention { .. } => LayoutFix::TheProject,
            LayoutStop::UnknownAddress { .. }
            | LayoutStop::BadChoice { .. }
            | LayoutStop::NotAJudgement { .. }
            | LayoutStop::NotInForm { .. }
            | LayoutStop::TableTwice(_)
            | LayoutStop::ColumnTwice(_)
            | LayoutStop::TakenElsewhere(_) => LayoutFix::AnotherValue,
        }
    }

    /// The address of the change that stopped the layout because no row takes it (no row has
    /// the address, or the row takes a name and not a choice, or the other way round); `None`
    /// for any other stop.
    pub fn change_with_no_row(&self) -> Option<&str> {
        match self {
            LayoutStop::UnknownAddress { address, .. }
            | LayoutStop::BadChoice { address, .. }
            | LayoutStop::NotAJudgement { address, .. } => Some(address),
            _ => None,
        }
    }
}

impl TableLayout {
    /// The tables of an aggregate: by rule, with the judgements and names the changes give,
    /// every name checked, and every row's status worked out.
    ///
    /// Example: design §6.1's `Workout` with no changes is `workouts`, `entries` and `sets`,
    /// with `Weight` inlined into `sets` as `weight_value` and `weight_unit`, marked
    /// `default · not reviewed`; with `Workout.entries.sets.weight=table` a `weights` table
    /// follows `sets`.
    pub fn propose(
        aggregate: &Aggregate,
        conventions: &TableConventions,
        kinds: &Rows,
        changes: &TableChanges,
        other: &OtherTables,
    ) -> Result<TableLayout, LayoutStop> {
        let by_rule = tables_by_rule(aggregate, conventions, kinds, changes, other)?;
        by_rule.every_change_has_its_row(changes)?;
        let named = by_rule.named(changes);
        named.names_are_usable(changes, other, &conventions.names)?;
        Ok(named.with_statuses(changes))
    }

    /// The name the rules give the table or column at this address, before any rename; empty
    /// when no table or column has it.
    ///
    /// Example: with `Workout.entries=workout_entries`, `Workout.entries` was proposed as
    /// `entries`.
    pub fn proposed_name(&self, address: &str) -> &str {
        self.proposed.get(address).map_or("", String::as_str)
    }

    /// The word the screen shows for a kind: the kinds table's `shown` cell, else the kind's
    /// own key.
    ///
    /// Example: with `shown = "sqlite"`, `ref` shows as `TEXT`; without it, as `ref`.
    pub fn shown_kind<'k>(&'k self, kind: &'k str) -> &'k str {
        self.kind_words.get(kind).map_or(kind, String::as_str)
    }

    /// The judgement point that gave the table at this address, when one did.
    pub fn judgement_giving(&self, table: &str) -> Option<&JudgementPoint> {
        self.judgements
            .iter()
            .find(|point| judged_table_address(&point.address) == table)
    }

    /// The table at this address.
    pub fn table_at(&self, address: &str) -> Option<&LaidTable> {
        self.tables.iter().find(|table| table.address == address)
    }

    /// Every row's address in screen order: each table, then its columns, a judgement point
    /// just before the first column it inlined.
    pub fn addresses(&self) -> Vec<String> {
        let mut rows: Vec<String> = Vec::new();
        for table in &self.tables {
            rows.push(table.address.clone());
            for column in &table.columns {
                if let Some(point) = &column.spot.inlined_by
                    && !rows.contains(point)
                {
                    rows.push(point.clone());
                }
                rows.push(column.address.clone());
            }
        }
        rows
    }

    /// Each change names a row; a choice names a judgement point, and a name a table or a
    /// column (a judgement point given its own table is a table too).
    fn every_change_has_its_row(&self, changes: &TableChanges) -> Result<(), LayoutStop> {
        changes.all().iter().try_for_each(|change| {
            let point = self
                .judgements
                .iter()
                .find(|point| point.address == change.address);
            let named_row = self.table_at(&change.address).is_some()
                || self.column_at(&change.address).is_some();
            match (change.is_a_choice(), point, named_row) {
                (true, Some(_), _) | (false, _, true) => Ok(()),
                (true, None, true) => Err(LayoutStop::NotAJudgement {
                    address: change.address.clone(),
                    value: change.value.clone(),
                }),
                (false, Some(point), false) => Err(LayoutStop::BadChoice {
                    address: change.address.clone(),
                    value: change.value.clone(),
                    field: point.field.clone(),
                }),
                (_, None, false) => Err(LayoutStop::UnknownAddress {
                    address: change.address.clone(),
                    rows: self.addresses(),
                }),
            }
        })
    }

    fn column_at(&self, address: &str) -> Option<&Column> {
        self.tables
            .iter()
            .flat_map(|table| &table.columns)
            .find(|column| column.address == address)
    }

    /// The layout with every name a change gives: (1) the names the rules proposed, kept for
    /// the form; (2) each renamed table and column; (3) each link to a table (a parent, a
    /// reference's target) following its table's new name.
    fn named(self, changes: &TableChanges) -> TableLayout {
        let proposed = self.proposed_names();
        let tables = renamed(self.tables, changes);
        TableLayout {
            tables: with_links_followed(tables),
            proposed,
            ..self
        }
    }

    /// Every table's and column's name as the rules give it, by address.
    fn proposed_names(&self) -> BTreeMap<String, String> {
        self.tables
            .iter()
            .flat_map(|table| {
                let columns = table
                    .columns
                    .iter()
                    .map(|column| (column.address.clone(), column.name.clone()));
                std::iter::once((table.address.clone(), table.name.clone())).chain(columns)
            })
            .collect()
    }

    /// Every name given is in the pack's form (`names`); table names are used once, and by no other record; column
    /// names once in their table.
    fn names_are_usable(
        &self,
        changes: &TableChanges,
        other: &OtherTables,
        form: &str,
    ) -> Result<(), LayoutStop> {
        self.names_are_in_the_form(changes, form)?;
        self.table_names_are_used_once(changes)?;
        self.column_names_are_used_once(changes)?;
        self.no_table_is_taken_elsewhere(changes, other)
    }

    fn names_are_in_the_form(&self, changes: &TableChanges, form: &str) -> Result<(), LayoutStop> {
        match changes
            .all()
            .iter()
            .find(|change| !change.is_a_choice() && !is_in_form(&change.value, form))
        {
            Some(change) => Err(LayoutStop::NotInForm {
                address: change.address.clone(),
                name: change.value.clone(),
                form: form.to_string(),
            }),
            None => Ok(()),
        }
    }

    fn table_names_are_used_once(&self, changes: &TableChanges) -> Result<(), LayoutStop> {
        let named: Vec<(&str, &str)> = self
            .tables
            .iter()
            .map(|table| (table.address.as_str(), table.name.as_str()))
            .collect();
        match first_twice(&named, changes) {
            Some((change, name, addresses)) => Err(LayoutStop::TableTwice(Box::new(NameTwice {
                change,
                table: String::new(),
                name,
                addresses,
            }))),
            None => Ok(()),
        }
    }

    fn column_names_are_used_once(&self, changes: &TableChanges) -> Result<(), LayoutStop> {
        self.tables.iter().try_for_each(|table| {
            let named: Vec<(&str, &str)> = table
                .columns
                .iter()
                .map(|column| (column.address.as_str(), column.name.as_str()))
                .collect();
            match first_twice(&named, changes) {
                Some((change, name, addresses)) => {
                    Err(LayoutStop::ColumnTwice(Box::new(NameTwice {
                        change,
                        table: table.name.clone(),
                        name,
                        addresses,
                    })))
                }
                None => Ok(()),
            }
        })
    }

    fn no_table_is_taken_elsewhere(
        &self,
        changes: &TableChanges,
        other: &OtherTables,
    ) -> Result<(), LayoutStop> {
        let taken = self
            .tables
            .iter()
            .find_map(|table| Some((table, other.holding(&table.name)?)));
        match taken {
            Some((table, record)) => Err(LayoutStop::TakenElsewhere(Box::new(TakenElsewhere {
                change: renaming_change(changes, &table.address),
                address: table.address.clone(),
                name: table.name.clone(),
                root: record.root.clone(),
                record: record.path.clone(),
            }))),
            None => Ok(()),
        }
    }

    /// Each table, column and judgement point given its status from the changes. A name changed
    /// back to the one the rules give is the rule's again.
    fn with_statuses(self, changes: &TableChanges) -> TableLayout {
        let proposed = self.proposed.clone();
        let name_status = |address: &str| match changes.at(address) {
            Some(change)
                if !change.is_a_choice() && proposed.get(address) != Some(&change.value) =>
            {
                origin_status(change.origin)
            }
            _ => RowStatus::Rule,
        };
        let tables = self
            .tables
            .into_iter()
            .map(|table| LaidTable {
                status: name_status(&table.address),
                columns: table
                    .columns
                    .into_iter()
                    .map(|column| Column {
                        status: name_status(&column.address),
                        ..column
                    })
                    .collect(),
                ..table
            })
            .collect();
        let judgements = self
            .judgements
            .into_iter()
            .map(|point| JudgementPoint {
                status: match changes.at(&point.address) {
                    Some(change) if change.is_a_choice() => match change.origin {
                        ChangeOrigin::Given => RowStatus::Chosen,
                        ChangeOrigin::Record => RowStatus::FromRecord,
                    },
                    _ => RowStatus::NotReviewed {
                        alternative: point.choice.other(),
                    },
                },
                ..point
            })
            .collect();
        TableLayout {
            tables,
            judgements,
            ..self
        }
    }
}

/// `Renamed` for a name given now, `FromRecord` for one the record gave.
fn origin_status(origin: ChangeOrigin) -> RowStatus {
    match origin {
        ChangeOrigin::Given => RowStatus::Renamed,
        ChangeOrigin::Record => RowStatus::FromRecord,
    }
}

/// The first name two rows share, with the change that gave it when one did. The row the
/// change renamed is named first.
fn first_twice(
    named: &[(&str, &str)],
    changes: &TableChanges,
) -> Option<(Option<String>, String, [String; 2])> {
    named.iter().enumerate().find_map(|(at, (address, name))| {
        let (other, _) = named[at + 1..].iter().find(|(_, later)| later == name)?;
        let (first, second) = match renaming_change(changes, other) {
            Some(_) => (*other, *address),
            None => (*address, *other),
        };
        Some((
            renaming_change(changes, first),
            name.to_string(),
            [first.to_string(), second.to_string()],
        ))
    })
}

/// The change that renamed the row at this address, as written (`Workout.entries=sets`).
fn renaming_change(changes: &TableChanges, address: &str) -> Option<String> {
    changes
        .at(address)
        .filter(|change| !change.is_a_choice())
        .map(|change| format!("{}={}", change.address, change.value))
}

/// Lower-case letters, digits and `_`, starting with a letter.
/// Whether a name is already in the pack's form: the filter `form` (`snake`) leaves it as it is.
///
/// Example: in `snake`, `workout_entries` is and `WorkoutEntries` is not; in `kebab`,
/// `workout-entries` is.
fn is_in_form(name: &str, form: &str) -> bool {
    !name.is_empty()
        && sorcerer_core::domain::name_forms::apply_filter(form, name)
            .is_ok_and(|formed| formed == name)
}

/// The tables with the name each change gives a table or a column; a choice renames nothing.
fn renamed(tables: Vec<LaidTable>, changes: &TableChanges) -> Vec<LaidTable> {
    let name_at = |address: &str, name: String| match changes.at(address) {
        Some(change) if !change.is_a_choice() => change.value.clone(),
        _ => name,
    };
    tables
        .into_iter()
        .map(|table| LaidTable {
            name: name_at(&table.address, table.name),
            columns: table
                .columns
                .into_iter()
                .map(|column| Column {
                    name: name_at(&column.address, column.name),
                    ..column
                })
                .collect(),
            ..table
        })
        .collect()
}

/// The tables with every link to one of them (a parent, a column's target) carrying that
/// table's name now. A parent's column is a column like any other, renamed with the rest.
fn with_links_followed(tables: Vec<LaidTable>) -> Vec<LaidTable> {
    let names: BTreeMap<String, String> = tables
        .iter()
        .map(|table| (table.address.clone(), table.name.clone()))
        .collect();
    let follow = |target: TableRef| match target {
        TableRef::Here { address, .. } => TableRef::Here {
            name: names.get(&address).cloned().unwrap_or_default(),
            address,
        },
        elsewhere => elsewhere,
    };
    tables
        .into_iter()
        .map(|table| LaidTable {
            parent: table.parent.map(follow),
            columns: table
                .columns
                .into_iter()
                .map(|column| Column {
                    target: column.target.map(follow),
                    ..column
                })
                .collect(),
            ..table
        })
        .collect()
}
