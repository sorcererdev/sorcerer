//! The record a plan rewrites for each root it read (design §6.8): the model's shape now, the
//! tables approved when the generator lays tables out, and this step's time and files, beside
//! what the other steps left there.

use std::collections::BTreeMap;
use std::path::Path;

use crate::domain::aggregate::{Aggregate, SharedTarget};

use crate::domain::aggregate_record::{
    AggregateRecord, ApprovedTables, Choice, ShapeLines, StepRun, record_path,
};
use crate::domain::generator::{Asked, Generator, InputKind, Remember};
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

/// The record of each root input's aggregate, as the plan leaves it, one file per record: (1)
/// the record there now, or as this plan has it so far
/// (one that does not read stops the plan, [`PlanStop::RecordUnreadable`]: rewriting it would
/// lose its other steps); (2) its tables replaced by those a tables input of this root
/// approved, with the model's shape, else kept with the shape they were approved for (a record
/// without tables takes the model's shape);
/// (3) this step's run put in (its time now, the files it created now and before), the other
/// steps' and the checks kept, `shared` copied from the model; (4) the inputs it remembers for
/// this root put in (`[choices.<input>]`, see [`choices_remembered`]), the others kept. Each is
/// a new file, or the record changed as a whole.
///
/// Example: `persistence` with `root = Workout` and
/// `tables = "Workout.entries.sets.weight=table"` plans
/// `.sorcerer/spellbook/records/workouts.workout.toml` with the change, the four tables and
/// `[steps.persistence]`.
pub fn record_edits(
    sources: &InputSources,
    values: &Values,
    step: &ThisStep,
    planned: &[PlannedFile],
) -> Result<Vec<PlannedFile>, PlanStop> {
    step.generator
        .inputs
        .iter()
        .filter(|(_, input)| input.is_root())
        .filter_map(|(name, _)| Some((name, values.get(name).filter(|v| !v.is_empty())?)))
        .try_fold(Vec::new(), |records: Vec<PlannedFile>, (name, value)| {
            let aggregate = aggregates_for(sources, step.generator)
                .and_then(|found| root_named(found, name, value))
                .map_err(PlanStop::Input)?;
            let kept = KeptForRoot {
                approved: tables_approved_for(step.generator, values, name),
                remembered: choices_remembered(step.generator, values, name),
            };
            let planned_before = PlannedSoFar {
                plan: planned,
                records: &records,
            };
            let record = record_file(sources, aggregate, kept, step, &planned_before)?;
            let path = record.path.clone();
            let others = records.into_iter().filter(|file| file.path != path);
            Ok(others.chain([record]).collect())
        })
}

/// The files planned before a record is made: the plan's (a `[[uses]]` may have planned a
/// record already) and the records this step made for its earlier root inputs.
struct PlannedSoFar<'a> {
    plan: &'a [PlannedFile],
    records: &'a [PlannedFile],
}

impl PlannedSoFar<'_> {
    /// The record planned at this path, the latest first; `None` when none is.
    fn record_at(&self, path: &str) -> Option<&PlannedFile> {
        self.records
            .iter()
            .chain(self.plan)
            .find(|file| file.path == path && file.record_of.is_some())
    }
}

/// What this step keeps in one root's record beside its run: the tables it approved (`None`
/// when the generator lays none out) and the inputs it remembers.
struct KeptForRoot {
    approved: Option<ApprovedTables>,
    remembered: BTreeMap<String, Choice>,
}

/// The inputs with `remember = true` whose record is this root input's
/// ([`Generator::root_input_of`]) and that were asked: a picks input keeps the offered items it
/// left unticked, any other its value.
///
/// Example: `verbs` with `methods = "log_set"` over Workout keeps `methods` with `left_out =
/// ["add_entry"]`; `writes`, not asked for an owned root, is not kept.
fn choices_remembered(
    generator: &Generator,
    values: &Values,
    root_input: &str,
) -> BTreeMap<String, Choice> {
    generator
        .inputs
        .iter()
        .filter(|(_, input)| input.remember == Remember::Yes)
        .filter(|(name, _)| generator.root_input_of(name) == Some(root_input))
        .filter(|(name, _)| values.asked(name) == Asked::Yes)
        .map(|(name, _)| {
            let choice = match values.picked(name) {
                Some(picked) => Choice {
                    value: None,
                    left_out: picked.left_out.clone(),
                },
                None => Choice {
                    value: Some(values.get(name).unwrap_or_default().to_string()),
                    left_out: Vec::new(),
                },
            };
            (name.clone(), choice)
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

/// One aggregate's record rewritten for this step, as a planned file: built on the record
/// planned before it in this plan when there is one (a used step's, an earlier root input's),
/// else on the record on disk.
fn record_file(
    sources: &InputSources,
    aggregate: &Aggregate,
    kept: KeptForRoot,
    step: &ThisStep,
    planned_before: &PlannedSoFar,
) -> Result<PlannedFile, PlanStop> {
    let path = record_path(&aggregate.feature, &aggregate.name);
    let earlier = match planned_before.record_at(&path) {
        Some(file) => AggregateRecord::read(&file.text).ok(),
        None => sources
            .records
            .read(&aggregate.feature, &aggregate.name)
            .map_err(PlanStop::RecordUnreadable)?,
    };
    let (shape, tables) = shape_and_tables(aggregate, kept.approved, earlier.as_ref());
    let choices = choices_after(earlier.as_ref(), kept.remembered);
    let (mut steps, checks) = earlier
        .map(|record| (record.steps, record.checks))
        .unwrap_or_default();
    let created_before = steps
        .get(&step.generator.id)
        .map(|run| run.files.clone())
        .unwrap_or_default();
    steps.insert(
        step.generator.id.clone(),
        StepRun {
            at: step.at.clone(),
            files: files_created(created_before, &step.created),
        },
    );
    let record = AggregateRecord {
        root: aggregate.name.clone(),
        feature: aggregate.feature.clone(),
        shape,
        tables,
        steps,
        shared: Some(aggregate.sharing == SharedTarget::Yes),
        checks,
        choices,
    };
    let text = record.written();
    let file = match sources.view.text(Path::new(&path)) {
        Ok(before) => PlannedFile::changed(path, before, text),
        Err(_) => PlannedFile::new_file(path, text),
    };
    Ok(file.as_record_of(&aggregate.name))
}

/// The record's choices after this step: the earlier ones, each this step remembers put in
/// their place.
fn choices_after(
    earlier: Option<&AggregateRecord>,
    remembered: BTreeMap<String, Choice>,
) -> BTreeMap<String, Choice> {
    let before = earlier
        .map(|record| record.choices.clone())
        .unwrap_or_default();
    before.into_iter().chain(remembered).collect()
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

/// The files a step has created over its runs: those it created before, then those it creates
/// now, each once. A run whose files are all there already (`on_exists = "skip"`) creates none,
/// and must not make the record forget the first run's.
fn files_created(before: Vec<String>, now: &[String]) -> Vec<String> {
    let new_now = now.iter().filter(|path| !before.contains(path)).cloned();
    before.iter().cloned().chain(new_now).collect()
}
