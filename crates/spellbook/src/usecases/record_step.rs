//! The record a plan rewrites for each root it read (design §6.8): the model's shape now, the
//! tables approved when the generator lays tables out, and this step's time and files, beside
//! what the other steps left there.

use std::path::Path;

use crate::domain::aggregate::Aggregate;
use crate::domain::aggregate_record::{
    AggregateRecord, ApprovedTables, ShapeLines, StepRun, record_path,
};
use crate::domain::generator::{Generator, InputKind};
use crate::domain::inputs::Values;
use crate::domain::plan::{PlanStop, PlannedFile};
use crate::usecases::choices_for::{InputSources, aggregates_for, root_named};

/// This step's run, as a record keeps it: the generator, when the plan was made (RFC 3339) and
/// the files it creates.
pub struct ThisStep<'a> {
    pub generator: &'a Generator,
    pub at: String,
    pub created: Vec<String>,
}

/// The record of each root input's aggregate, as the plan leaves it: (1) the record there now
/// (one that does not read stops the plan, [`PlanStop::RecordUnreadable`]: rewriting it would
/// lose its other steps); (2) its tables replaced by those a tables input of this root
/// approved, with the model's shape, else kept with the shape they were approved for (a record
/// without tables takes the model's shape);
/// (3) this step's run put in, the other steps' kept. Each is a new file, or the record
/// changed as a whole.
///
/// Example: `persistence` with `root = Workout` and
/// `tables = "Workout.entries.sets.weight=table"` plans
/// `.sorcerer/spellbook/records/workouts.workout.toml` with the change, the four tables and
/// `[steps.persistence]`.
pub fn record_edits(
    sources: &InputSources,
    values: &Values,
    step: &ThisStep,
) -> Result<Vec<PlannedFile>, PlanStop> {
    step.generator
        .inputs
        .iter()
        .filter(|(_, input)| input.is_root())
        .filter_map(|(name, _)| Some((name, values.get(name).filter(|v| !v.is_empty())?)))
        .map(|(name, value)| {
            let aggregate = aggregates_for(sources, step.generator)
                .and_then(|found| root_named(found, name, value))
                .map_err(PlanStop::Input)?;
            let approved = tables_approved_for(step.generator, values, name);
            record_file(sources, aggregate, approved, step)
        })
        .collect()
}

/// The tables a tables input of this root input approved; `None` when the generator has none.
fn tables_approved_for(
    generator: &Generator,
    values: &Values,
    root_input: &str,
) -> Option<ApprovedTables> {
    generator
        .inputs
        .iter()
        .find(|(_, input)| matches!(&input.kind, InputKind::Tables { of } if of == root_input))
        .and_then(|(name, _)| values.layout(name))
        .map(|proposed| ApprovedTables::of(&proposed.layout, &proposed.changes))
}

/// One aggregate's record rewritten for this step, as a planned file.
fn record_file(
    sources: &InputSources,
    aggregate: &Aggregate,
    approved: Option<ApprovedTables>,
    step: &ThisStep,
) -> Result<PlannedFile, PlanStop> {
    let path = record_path(&aggregate.feature, &aggregate.name);
    let earlier = sources
        .records
        .read(&aggregate.feature, &aggregate.name)
        .map_err(PlanStop::RecordUnreadable)?;
    let (shape, tables) = shape_and_tables(aggregate, approved, earlier.as_ref());
    let mut steps = earlier.map(|record| record.steps).unwrap_or_default();
    steps.insert(
        step.generator.id.clone(),
        StepRun {
            at: step.at.clone(),
            files: step.created.clone(),
        },
    );
    let record = AggregateRecord {
        root: aggregate.name.clone(),
        feature: aggregate.feature.clone(),
        shape,
        tables,
        steps,
    };
    let text = record.written();
    let file = match sources.view.text(Path::new(&path)) {
        Ok(before) => PlannedFile::changed(path, before, text),
        Err(_) => PlannedFile::new_file(path, text),
    };
    Ok(file.as_record_of(&aggregate.name))
}

/// The shape a record keeps and its tables. The shape is the one the tables were approved for:
/// the model's now when this step approves tables or the record has none; the earlier shape,
/// with the earlier tables, when this step approves none. So a step without a tables input never
/// makes old tables look current for a model that has changed since.
///
/// Example: `stow` approved `Workout.notes=remarks`, then `notes` is deleted and `peek` runs on
/// Workout: the record keeps the shape with `Workout.notes` and the change, so it stays stale
/// and the next `stow` proposes by rule.
fn shape_and_tables(
    aggregate: &Aggregate,
    approved: Option<ApprovedTables>,
    earlier: Option<&AggregateRecord>,
) -> (ShapeLines, Option<ApprovedTables>) {
    match (approved, earlier) {
        (Some(approved), _) => (ShapeLines::of(aggregate), Some(approved)),
        (
            None,
            Some(AggregateRecord {
                shape,
                tables: Some(tables),
                ..
            }),
        ) => (shape.clone(), Some(tables.clone())),
        (None, _) => (ShapeLines::of(aggregate), None),
    }
}
