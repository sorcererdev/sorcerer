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
/// lose its other steps); (2) its shape replaced by the
/// model's; (3) its tables replaced by those a tables input of this root approved, else kept;
/// (4) this step's run put in, the other steps' kept. Each is a new file, or the record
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
    let tables = approved.or_else(|| earlier.as_ref().and_then(|record| record.tables.clone()));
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
        shape: ShapeLines::of(aggregate),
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
