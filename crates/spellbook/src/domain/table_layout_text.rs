//! The tables screen (design §6.4) and the sentences of a stopped proposal.
//!
//! ```text
//! workouts   id ref, owner_id user → users, performed_on date, notes text optional
//! sets       id ref (surrogate), entry_id ref → entries, position int, reps int,
//!            weight_value float, weight_unit text
//!            weight: inline columns · default · not reviewed · alternative: own table
//! ```

use crate::domain::aggregate::Presence;
use crate::domain::table_layout::{
    Column, ColumnRole, Judgement, JudgementPoint, LaidTable, LayoutStop, RowStatus, TableLayout,
};

/// The screen, one line per string: each table's name and its own columns, then each value
/// inlined into it on a line of its own with its judgement under it, then a judgement that gave
/// the table and a changed name. A kind is shown by the kinds table's `shown` column.
pub fn tables_text(layout: &TableLayout) -> Vec<String> {
    let width = layout
        .tables
        .iter()
        .map(|table| table.name.chars().count())
        .max()
        .unwrap_or(0)
        + 3;
    layout
        .tables
        .iter()
        .flat_map(|table| table_lines(layout, table, width))
        .collect()
}

/// One table's lines: its columns, grouped, with the lines that say how it came to be.
fn table_lines(layout: &TableLayout, table: &LaidTable, width: usize) -> Vec<String> {
    let groups = column_groups(table);
    let last_group = groups.len().saturating_sub(1);
    let indent = " ".repeat(width);
    let mut lines = Vec::new();
    for (at, (point, columns)) in groups.iter().enumerate() {
        let cells: Vec<String> = columns
            .iter()
            .map(|column| cell_text(layout, column))
            .collect();
        let comma = if at < last_group { "," } else { "" };
        let lead = match at {
            0 => format!("{:<width$}", table.name),
            _ => indent.clone(),
        };
        lines.push(
            format!("{lead}{}{comma}", cells.join(", "))
                .trim_end()
                .to_string(),
        );
        if let Some(point) = point.and_then(|address| judgement_at(layout, address)) {
            lines.push(format!("{indent}{}", judgement_text(point)));
        }
    }
    if let Some(point) = layout.judgement_giving(&table.address) {
        lines.push(format!("{indent}{}", judgement_text(point)));
    }
    if table.status != RowStatus::Rule {
        lines.push(format!("{indent}table name: {}", status_text(table.status)));
    }
    lines
}

/// The table's own columns first, then the columns of each inlined value, in order.
fn column_groups(table: &LaidTable) -> Vec<(Option<&str>, Vec<&Column>)> {
    let mut groups: Vec<(Option<&str>, Vec<&Column>)> = vec![(None, Vec::new())];
    for column in &table.columns {
        let point = column.spot.inlined_by.as_deref();
        match groups.iter_mut().find(|(known, _)| *known == point) {
            Some((_, columns)) => columns.push(column),
            None => groups.push((point, vec![column])),
        }
    }
    groups
}

fn judgement_at<'l>(layout: &'l TableLayout, address: &str) -> Option<&'l JudgementPoint> {
    layout
        .judgements
        .iter()
        .find(|point| point.address == address)
}

/// `entry_id ref → entries`, `notes text optional`, `id ref (surrogate)`, `reps int · renamed`.
fn cell_text(layout: &TableLayout, column: &Column) -> String {
    let kind = layout.shown_kind(&column.kind);
    let null = match column.presence {
        Presence::Optional => " optional",
        Presence::Always => "",
    };
    let target = column
        .target
        .as_ref()
        .map(|target| format!(" → {}", target.name()))
        .unwrap_or_default();
    let surrogate = match column.role {
        ColumnRole::Surrogate => " (surrogate)",
        _ => "",
    };
    let status = match column.status {
        RowStatus::Rule => String::new(),
        other => format!(" · {}", status_text(other)),
    };
    format!("{} {kind}{null}{target}{surrogate}{status}", column.name)
}

/// `weight: inline columns · default · not reviewed · alternative: own table`.
fn judgement_text(point: &JudgementPoint) -> String {
    format!(
        "{}: {} · {}",
        point.field,
        choice_text(point.choice),
        status_text(point.status)
    )
}

/// A judgement's choice as the screen and the form's menu label it.
pub fn choice_text(choice: Judgement) -> &'static str {
    match choice {
        Judgement::Inline => "inline columns",
        Judgement::Table => "own table",
    }
}

/// How a row came to be, in one word or two: `rule`, `not reviewed`, `chosen`, `renamed` or
/// `from the record` (an editor colours a row by it; [`status_text`] is what it shows).
pub fn status_word(status: RowStatus) -> &'static str {
    match status {
        RowStatus::Rule => "rule",
        RowStatus::NotReviewed { .. } => "not reviewed",
        RowStatus::Chosen => "chosen",
        RowStatus::Renamed => "renamed",
        RowStatus::FromRecord => "from the record",
    }
}

/// How a row came to be, in words.
pub fn status_text(status: RowStatus) -> String {
    match status {
        RowStatus::Rule => "rule".into(),
        RowStatus::NotReviewed { alternative } => format!(
            "default · not reviewed · alternative: {}",
            choice_text(alternative)
        ),
        RowStatus::Chosen => "chosen".into(),
        RowStatus::Renamed => "renamed".into(),
        RowStatus::FromRecord => "from the record".into(),
    }
}

/// The sentence for a proposal that stopped, made while planning the step (generator) `step`.
///
/// Example: with `step = "persistence"`, "Workout.entries.exercise refers to Exercise, which has
/// no repository yet: run persistence for Exercise first".
pub fn layout_stop_text(stop: &LayoutStop, step: &str) -> String {
    match stop {
        LayoutStop::NotStored { address, target } => format!(
            "{address} refers to {target}, which has no repository yet: run {step} for \
             {target} first"
        ),
        LayoutStop::NotWritten { address, target } => {
            format!("{address} refers to {target}, which is not written yet: write {target} first")
        }
        LayoutStop::NotUnderstood { fields } => not_understood_fields_text(fields),
        LayoutStop::NotLaidOut { address, why } => format!("{address}: {why}"),
        LayoutStop::Convention { why } => why.clone(),
        LayoutStop::UnknownAddress { address, rows } => format!(
            "{address}: no row has this address; the rows are {}",
            rows.join(", ")
        ),
        LayoutStop::BadChoice {
            address,
            value,
            field,
        } => format!(
            "{address}={value}: {field} is inline columns or its own table: write inline or table"
        ),
        LayoutStop::NotAJudgement { address, value } => format!(
            "{address}={value}: only an owned value or an enum with data is inline or a table; \
             give a table a name"
        ),
        LayoutStop::NotInForm {
            address,
            name,
            form,
        } => format!(
            "{address}={name}: a name is {form} ({})",
            sorcerer_core::domain::name_forms::apply_filter(form, name)
                .unwrap_or_else(|_| name.to_lowercase())
        ),
        LayoutStop::TableTwice(twice) => match &twice.change {
            Some(change) => format!(
                "{change}: {} is already the table {}; a table name is used once",
                twice.addresses[1], twice.name
            ),
            None => format!(
                "{} and {} are both the table {}: rename one ({}=…)",
                twice.addresses[0], twice.addresses[1], twice.name, twice.addresses[1]
            ),
        },
        LayoutStop::ColumnTwice(twice) => match &twice.change {
            Some(change) => format!(
                "{change}: {} is already the column {} of {}; a column name is used once in its \
                 table",
                twice.addresses[1], twice.name, twice.table
            ),
            None => format!(
                "{} and {} are both the column {} of {}: rename one ({}=…)",
                twice.addresses[0], twice.addresses[1], twice.name, twice.table, twice.addresses[1]
            ),
        },
        LayoutStop::TakenElsewhere(taken) => match &taken.change {
            Some(change) => format!(
                "{change}: {} is a table of {}, in {}",
                taken.name, taken.root, taken.record
            ),
            None => format!(
                "{} is the table {}, a table of {}, in {}: rename it ({}=…)",
                taken.address, taken.name, taken.root, taken.record, taken.address
            ),
        },
    }
}

/// The fields the model could not read: one line for one field, else a count and a line each.
///
/// Example: `the model has 2 fields it cannot read:` then `  Workout.a: NaiveDate is not a
/// kind, …` and `  Workout.b: …`.
fn not_understood_fields_text(fields: &[(String, String)]) -> String {
    match fields {
        [(address, why)] => format!("{address}: {why}"),
        _ => {
            let lines: Vec<String> = fields
                .iter()
                .map(|(address, why)| format!("  {address}: {why}"))
                .collect();
            format!(
                "the model has {} fields it cannot read:\n{}",
                fields.len(),
                lines.join("\n")
            )
        }
    }
}
