//! The tables a tables input lays out for its root: proposed by rule from the model, seeded by
//! the aggregate's record while the record's shape is the model's, and changed by what the
//! person gave.

use crate::domain::aggregate::Aggregate;
use crate::domain::aggregate_record::{AggregateRecord, RecordAge, record_path};
use crate::domain::aggregate_text::no_model_toml_text;
use crate::domain::generator::Generator;
use crate::domain::inputs::{InputStop, LayoutFix};
use crate::domain::model_conventions::TableConventions;
use crate::domain::proposed_tables::{ProposedTables, RecordSeen};
use crate::domain::table_changes::{ChangeOrigin, TableChanges, changes_stop_text};
use crate::domain::table_layout::{LayoutStop, OtherTables, TableLayout};
use crate::domain::table_layout_text::layout_stop_text;
use crate::domain::tables::Rows;
use crate::ports::records::Records;
use crate::usecases::choices_for::{InputSources, aggregates_for, root_named};

/// One tables input to lay out: its name and the changes given for it, and the root input it
/// lays out (`of`) with that input's value.
pub struct TablesAsked<'a> {
    pub input: &'a str,
    pub changes: &'a str,
    pub root_input: &'a str,
    pub root: &'a str,
}

/// The tables of the aggregate the root input names: (1) its aggregate, read once per request;
/// (2) its record, a seed only while its shape is the model's; (3) the changes given, which win
/// over the record's address by address; (4) the proposal, which may not take a table another
/// aggregate's record holds, and which drops a record's change no row takes any more (a rename
/// of a table the person has turned back into columns) instead of stopping on it.
///
/// Example: with `root = Workout`, no record and `Workout.entries.sets.weight=table` given, the
/// tables are `workouts`, `entries`, `sets` and `weights`; with Exercise not stored yet it stops
/// with "Workout.entries.exercise refers to Exercise, which has no repository yet: run
/// persistence for Exercise first" (the step is the generator being planned).
pub fn propose_tables(
    sources: &InputSources,
    generator: &Generator,
    asked: &TablesAsked,
) -> Result<ProposedTables, InputStop> {
    let aggregate = aggregate_of(sources, generator, asked)?;
    let seed = match record_of(sources.records, aggregate) {
        (_, Some(record)) => record.changes(),
        (_, None) => TableChanges::default(),
    };
    let given = TableChanges::read(asked.changes)
        .map_err(|stop| layout_stop(asked, changes_stop_text(&stop), LayoutFix::AnotherValue))?;
    let (conventions, kinds) =
        conventions_of(generator).map_err(|why| layout_stop(asked, why, LayoutFix::TheProject))?;
    let laying = Laying {
        aggregate,
        conventions,
        kinds,
        other: other_tables(
            sources.records,
            aggregate,
            &aggregates_for(sources, generator)?.aggregates(),
        ),
    };
    laying
        .proposed(given.over(&seed), Vec::new())
        .map_err(|stop| layout_stop(asked, layout_stop_text(&stop, &generator.id), stop.fix()))
}

/// What one aggregate's tables are laid out from, but the changes.
struct Laying<'a> {
    aggregate: &'a Aggregate,
    conventions: &'a TableConventions,
    kinds: &'a Rows,
    other: OtherTables,
}

impl Laying<'_> {
    /// The tables with these changes. When the layout stops on a change from the record that
    /// no row takes, that change is dropped (and named in `dropped`) and the rest tried again;
    /// a given change that no row takes still stops.
    ///
    /// Example: the record renames `Workout.entries.sets.weight#table`, and `…weight=inline` is
    /// given: there is no such table now, so the rename is dropped and the weight is inlined.
    fn proposed(
        &self,
        changes: TableChanges,
        dropped: Vec<String>,
    ) -> Result<ProposedTables, LayoutStop> {
        match TableLayout::propose(
            self.aggregate,
            self.conventions,
            self.kinds,
            &changes,
            &self.other,
        ) {
            Ok(layout) => Ok(ProposedTables {
                layout,
                changes,
                dropped,
            }),
            Err(stop) => match record_change_with_no_row(&stop, &changes) {
                Some(pair) => {
                    let address = stop.change_with_no_row().unwrap_or_default();
                    self.proposed(changes.without(address), [dropped, vec![pair]].concat())
                }
                None => Err(stop),
            },
        }
    }
}

/// The record's change, as `address=value`, that the layout stopped on because no row takes it.
fn record_change_with_no_row(stop: &LayoutStop, changes: &TableChanges) -> Option<String> {
    let change = changes.at(stop.change_with_no_row()?)?;
    (change.origin == ChangeOrigin::Record).then(|| format!("{}={}", change.address, change.value))
}

/// The aggregate's record as the proposal finds it: none, current, stale or broken.
pub fn record_seen(sources: &InputSources, aggregate: &Aggregate) -> RecordSeen {
    record_of(sources.records, aggregate).0
}

/// The aggregate a tables input lays out.
pub fn aggregate_of<'s>(
    sources: &'s InputSources,
    generator: &Generator,
    asked: &TablesAsked,
) -> Result<&'s Aggregate, InputStop> {
    let found = aggregates_for(sources, generator)?;
    root_named(found, asked.root_input, asked.root)
}

/// What the record says, and the record itself when it is a seed (current).
fn record_of(
    records: &dyn Records,
    aggregate: &Aggregate,
) -> (RecordSeen, Option<AggregateRecord>) {
    let path = record_path(&aggregate.feature, &aggregate.name);
    match records.read(&aggregate.feature, &aggregate.name) {
        Ok(None) => (RecordSeen::None { path }, None),
        Ok(Some(record)) => match record.age(aggregate) {
            RecordAge::Current => (RecordSeen::Current { path }, Some(record)),
            RecordAge::Stale { what_changed } => (RecordSeen::Stale { path, what_changed }, None),
        },
        Err(problem) => (RecordSeen::Broken { problem }, None),
    }
}

/// The tables every other aggregate's record holds. A record that cannot be read holds none,
/// and nor does one whose aggregate is not in the project now (its feature was moved or its
/// root deleted): it is left behind, not a claim on table names.
///
/// Example: with `workouts/` moved to `training/`, `workouts.workout.toml` holds no tables, so
/// `training::Workout` may be laid out as `workouts` again.
fn other_tables(
    records: &dyn Records,
    aggregate: &Aggregate,
    in_the_project: &[&Aggregate],
) -> OtherTables {
    let own = record_path(&aggregate.feature, &aggregate.name);
    let is_in_the_project = |path: &str| {
        in_the_project
            .iter()
            .any(|found| record_path(&found.feature, &found.name) == path)
    };
    OtherTables::of(
        records
            .all()
            .into_iter()
            .filter(|(path, _)| *path != own && is_in_the_project(path))
            .filter_map(|(path, read)| Some(read.ok()?.other_record(&path)))
            .collect(),
    )
}

/// The `[tables]` conventions and the kinds table's rows (loading checked both are there).
fn conventions_of(generator: &Generator) -> Result<(&TableConventions, &Rows), String> {
    let model = generator.model.as_ref().ok_or_else(no_model_toml_text)?;
    let conventions = model.tables.as_ref().ok_or_else(no_tables_section_text)?;
    let kinds = generator
        .tables
        .rows(&model.kinds.table)
        .ok_or_else(|| no_kinds_table_text(&model.kinds.table))?;
    Ok((conventions, kinds))
}

fn no_tables_section_text() -> String {
    "model.toml has no [tables]".to_string()
}

fn no_kinds_table_text(table: &str) -> String {
    format!("tables.toml has no [{table}]")
}

fn layout_stop(asked: &TablesAsked, why: String, fix: LayoutFix) -> InputStop {
    InputStop::Layout {
        input: asked.input.to_string(),
        why,
        fix,
    }
}
