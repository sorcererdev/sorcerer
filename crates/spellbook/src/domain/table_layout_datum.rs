//! A table layout as a template and `--json` read it (see `layout_schema` for its parts): the
//! tables parent first, each with its columns, the path of tables down to it, and the values
//! inlined into it.

use sorcerer_core::domain::template_blocks::Datum;

use crate::domain::aggregate::{Held, Presence};
use crate::domain::aggregate_datum::{datum_json, used_kinds_datum};
use crate::domain::table_layout::{Column, Judgement, LaidTable, Sharing, TableLayout, TableRef};

impl TableLayout {
    /// The layout as a template reads it: `tables` (each `name`, `address`, `type`, `parent`,
    /// `parent_column`, `position`, `many`, `depth`, `path`, `columns`, `inlined`, `key`),
    /// `root_table`, `shared`, `has_parts` (more than the root's table), `has_lists` (a table
    /// holds a list) and `used_kinds` (each column's kind once, in the kinds table's import
    /// order, as `{ kind }`). `parent_column` and `position` are the names of the table's
    /// columns with those roles, so they follow a rename; each is empty when there is none.
    /// `key` is the table's key column as a record like each of its columns, every part empty
    /// when it has none.
    ///
    /// Example: `{= for t in tables.tables =}{= t.name =} {= end =}` over design §6.1's
    /// `Workout` writes `workouts entries sets `; `sets`'s `path` is `workouts` (parent column
    /// empty) then `entries` (parent column `workout_id`), so a template can join from `sets` up
    /// to the root without recursion.
    pub fn datum(&self) -> Datum {
        let tables = self
            .tables
            .iter()
            .map(|table| self.table_datum(table))
            .collect();
        record([
            ("tables", Datum::List(tables)),
            (
                "root_table",
                text(self.tables.first().map_or("", |table| table.name.as_str())),
            ),
            ("shared", Datum::Flag(self.sharing == Sharing::Shared)),
            ("has_parts", Datum::Flag(self.tables.len() > 1)),
            (
                "has_lists",
                Datum::Flag(self.tables.iter().any(|table| table.held == Held::Many)),
            ),
            (
                "used_kinds",
                used_kinds_datum(self.kind_order.used(self.column_kinds())),
            ),
        ])
    }

    /// The kind of every column of every table, the columns the rules add included.
    fn column_kinds(&self) -> impl Iterator<Item = &str> {
        self.tables
            .iter()
            .flat_map(|table| table.columns.iter().map(|column| column.kind.as_str()))
    }

    /// The layout as JSON, the same shape as [`TableLayout::datum`].
    pub fn json(&self) -> serde_json::Value {
        datum_json(&self.datum())
    }

    fn table_datum(&self, table: &LaidTable) -> Datum {
        record([
            ("name", text(&table.name)),
            ("address", text(&table.address)),
            ("type", text(&table.type_name)),
            (
                "parent",
                text(table.parent.as_ref().map_or("", TableRef::name)),
            ),
            ("parent_column", text(table.parent_column())),
            ("position", text(table.position_column())),
            ("many", Datum::Flag(table.held == Held::Many)),
            ("depth", text(&table.depth.to_string())),
            ("path", Datum::List(self.path_to(table))),
            (
                "columns",
                Datum::List(
                    table
                        .columns
                        .iter()
                        .map(|column| column_datum(column, &self.target_column_of(column)))
                        .collect(),
                ),
            ),
            ("inlined", Datum::List(self.inlined_into(table))),
            ("key", self.key_datum(table)),
        ])
    }

    /// The table's key column, as a column reads; every part empty when it has none.
    fn key_datum(&self, table: &LaidTable) -> Datum {
        match table.key() {
            Some(column) => column_datum(column, &self.target_column_of(column)),
            None => no_column_datum(),
        }
    }

    /// The tables from the root down to this one's parent, each with its own parent column and
    /// position column (empty when it has none), so a template can join and order up the path.
    fn path_to(&self, table: &LaidTable) -> Vec<Datum> {
        let above = match &table.parent {
            Some(TableRef::Here { address, .. }) => self.table_at(address),
            _ => None,
        };
        match above {
            None => Vec::new(),
            Some(parent) => {
                let step = record([
                    ("name", text(&parent.name)),
                    ("parent_column", text(parent.parent_column())),
                    ("position", text(parent.position_column())),
                ]);
                [self.path_to(parent), vec![step]].concat()
            }
        }
    }

    /// The judgement points inlined into this table.
    fn inlined_into(&self, table: &LaidTable) -> Vec<Datum> {
        self.judgements
            .iter()
            .filter(|point| point.holder == table.address && point.choice == Judgement::Inline)
            .map(|point| {
                record([
                    ("field", text(&point.field)),
                    ("type", text(&point.type_name)),
                    (
                        "optional",
                        Datum::Flag(point.presence == Presence::Optional),
                    ),
                ])
            })
            .collect()
    }
}

/// A column, with `target_column`: the key column of the table it points at, empty when it
/// points at none.
fn column_datum(column: &Column, target_column: &str) -> Datum {
    record([
        ("name", text(&column.name)),
        ("address", text(&column.address)),
        ("kind", text(&column.kind)),
        (
            "nullable",
            Datum::Flag(column.presence == Presence::Optional),
        ),
        ("role", text(column.role.word())),
        ("field", text(&column.field)),
        (
            "target",
            text(column.target.as_ref().map_or("", TableRef::name)),
        ),
        ("target_column", text(target_column)),
        ("core", text(&column.core)),
        ("refers_to", text(&column.refers_to)),
    ])
}

/// A column record with every part empty and every flag no.
fn no_column_datum() -> Datum {
    record([
        ("name", text("")),
        ("address", text("")),
        ("kind", text("")),
        ("nullable", Datum::Flag(false)),
        ("role", text("")),
        ("field", text("")),
        ("target", text("")),
        ("target_column", text("")),
        ("core", text("")),
        ("refers_to", text("")),
    ])
}

fn text(value: &str) -> Datum {
    Datum::Text(value.to_string())
}

fn record<const N: usize>(entries: [(&str, Datum); N]) -> Datum {
    Datum::Record(
        entries
            .into_iter()
            .map(|(name, datum)| (name.to_string(), datum))
            .collect(),
    )
}
