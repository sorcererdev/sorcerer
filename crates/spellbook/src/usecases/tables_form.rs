//! A tables input as the form describes it: the tables screen as rows an editor draws, each
//! table, column and judgement with its status and the note to show beside it, and the record
//! the tables were seeded from.

use serde::Serialize;

use crate::domain::aggregate::Presence;
use crate::domain::list_items::Choice;
use crate::domain::proposed_tables::{RecordSeen, record_not_used_text};
use crate::domain::table_layout::{Column, Judgement, JudgementPoint, LaidTable, TableLayout};
use crate::domain::table_layout_text::{choice_text, status_text, status_word};

/// What a tables input's control holds: the record and the tables. `tables` is left out when
/// they cannot be laid out (the input's `problem` says why); `record` is null when no aggregate
/// is chosen yet.
///
/// Example (JSON): `{ "record": { "path": ".sorcerer/spellbook/records/workouts.workout.toml",
/// "age": "current" }, "tables": [ … ] }`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct TablesShown {
    pub record: Option<FormRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tables: Option<Vec<FormTable>>,
}

/// The aggregate's record as the proposal found it. `age` is `none`, `current`, `stale` or
/// `broken`; `why` says why a stale or broken one was left aside; `dropped` holds the record's
/// changes no row takes any more (`Workout.entries.sets.weight#table=set_weights` once the
/// weight is inlined), left out of the proposal and of the record the step writes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FormRecord {
    pub path: String,
    pub age: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dropped: Vec<String>,
}

/// One table: its address, its name now and the name the rules give it (`proposed`, what a
/// rename goes back to), its status, its columns, and the judgements of the values it holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FormTable {
    pub address: String,
    pub name: String,
    pub proposed: String,
    pub status: &'static str,
    pub note: String,
    pub columns: Vec<FormColumn>,
    pub judgements: Vec<FormJudgement>,
}

/// One column. `shown` is its kind as the screen shows it (the kinds table's `shown` cell, else
/// the kind's key); `target` the table it points at, empty when it points at none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FormColumn {
    pub address: String,
    pub name: String,
    pub proposed: String,
    pub shown: String,
    pub nullable: bool,
    pub role: &'static str,
    pub target: String,
    pub status: &'static str,
    pub note: String,
}

/// One judgement point: an owned value or an enum with data, kept as inline columns or in a
/// table of its own. `choice` is one of `choices`' values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FormJudgement {
    pub address: String,
    pub field: String,
    #[serde(rename = "type")]
    pub type_name: String,
    pub choice: &'static str,
    pub choices: Vec<Choice>,
    pub status: &'static str,
    pub note: String,
}

/// The record as the form shows it.
pub fn form_record(seen: &RecordSeen) -> FormRecord {
    FormRecord {
        path: seen.path().to_string(),
        age: seen.age_word(),
        why: record_not_used_text(seen),
        dropped: Vec::new(),
    }
}

/// Every table of the layout, parent first, as the form's rows.
pub fn form_tables(layout: &TableLayout) -> Vec<FormTable> {
    layout
        .tables
        .iter()
        .map(|table| form_table(layout, table))
        .collect()
}

fn form_table(layout: &TableLayout, table: &LaidTable) -> FormTable {
    FormTable {
        address: table.address.clone(),
        name: table.name.clone(),
        proposed: layout.proposed_name(&table.address).to_string(),
        status: status_word(table.status),
        note: status_text(table.status),
        columns: table
            .columns
            .iter()
            .map(|column| form_column(layout, column))
            .collect(),
        judgements: layout
            .judgements
            .iter()
            .filter(|point| point.holder == table.address)
            .map(form_judgement)
            .collect(),
    }
}

fn form_column(layout: &TableLayout, column: &Column) -> FormColumn {
    FormColumn {
        address: column.address.clone(),
        name: column.name.clone(),
        proposed: layout.proposed_name(&column.address).to_string(),
        shown: layout.shown_kind(&column.kind).to_string(),
        nullable: column.presence == Presence::Optional,
        role: column.role.word(),
        target: column
            .target
            .as_ref()
            .map(|target| target.name().to_string())
            .unwrap_or_default(),
        status: status_word(column.status),
        note: status_text(column.status),
    }
}

fn form_judgement(point: &JudgementPoint) -> FormJudgement {
    let choices = [Judgement::Inline, Judgement::Table]
        .into_iter()
        .map(|choice| Choice {
            value: choice.word().to_string(),
            label: Some(choice_text(choice).to_string()),
        })
        .collect();
    FormJudgement {
        address: point.address.clone(),
        field: point.field.clone(),
        type_name: point.type_name.clone(),
        choice: point.choice.word(),
        choices,
        status: status_word(point.status),
        note: status_text(point.status),
    }
}
