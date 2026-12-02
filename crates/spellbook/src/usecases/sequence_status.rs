//! Where a root stands in a sequence, worked out from the project on every request: the files
//! each step names, the holes open in the files it covers or that its generator left for the
//! root, and its check.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::ports::view::CodebaseView;

use crate::domain::aggregate::Aggregate;
use crate::domain::aggregate_record::{AggregateRecord, CheckResult, CheckRun, RecordAge};
use crate::domain::fingerprint_files::{FileRead, Fingerprint};
use crate::domain::inputs::Values;
use crate::domain::picks::PickState;
use crate::domain::record::OpenHole;
use crate::domain::sequence::{RootPairs, Sequence, Step};
use crate::domain::step_status::{
    ChangedFile, CheckState, Checklist, HowChanged, RootOffered, StepFound, StepLine, StepStatus,
    Trusted,
};
use crate::ports::generation_store::GenerationStore;
use crate::ports::generators::Generators;
use crate::usecases::choices_for::{InputSources, aggregates_for};
use crate::usecases::find_aggregates::FoundAggregates;
use crate::usecases::open_holes::{HolesDeps, holes_still_open};
use crate::usecases::pick_offer::pick_offer;

/// What working out a checklist reads. Nothing here is written: a checklist is a question.
pub struct StatusDeps<'a> {
    /// The files, their shapes and the records, with the aggregates read once.
    pub sources: &'a InputSources<'a>,
    /// The files as the disk has them, which is what a check's command runs over. In the editor
    /// `sources` reads the open buffers instead, and a covered file whose buffer differs from
    /// the disk is told apart from one changed on disk. On the command line both are the disk.
    pub on_disk: &'a dyn CodebaseView,
    pub generators: &'a dyn Generators,
    /// The saved holes, looked for again in the files as `sources` has them.
    pub holes: HolesDeps<'a>,
    /// The generations applied: which root each one was for.
    pub generations: &'a dyn GenerationStore,
}

/// One root in one sequence: the aggregate, how the checklist names it, its pairs, its record
/// when it has one that reads, and the generations made for other roots.
pub struct RootInSequence<'s> {
    pub aggregate: &'s Aggregate,
    /// The name as given, or the first root's when none was.
    pub named: String,
    pub pairs: RootPairs,
    pub record: Option<AggregateRecord>,
    /// The ids of the generations whose root input names another aggregate: the holes they left
    /// are not this root's.
    pub generations_elsewhere: BTreeSet<String>,
}

/// The checklist of the root named `root` in the sequence (the first root the project's
/// `model.toml` finds when `root` is `None`): each step's status, in order. `trusted` says
/// whether the editor may run the checks (the command line passes [`Trusted::Yes`]). An error
/// is the sentence to stop with: no aggregates, or no root by that name.
///
/// Story: (1) find the root among the project's aggregates; (2) the holes still open, looked
/// for without forgetting any; (3) for each step in order: which of its files exist, the holes
/// that hold it back, its check's state (the record's last result for this sequence and this
/// command, kept only while the covered files' fingerprint is the same), and whether it waits
/// on the step before.
///
/// Example: for Workout with only `workout.rs` written, step 1 is done and step 2 not started.
pub fn sequence_status(
    deps: &StatusDeps,
    sequence: &Sequence,
    root: Option<&str>,
    trusted: Trusted,
) -> Result<Checklist, String> {
    let found = aggregates_of(deps, sequence)?;
    let here = root_in_sequence(deps, found, sequence, root)?;
    let holes =
        holes_still_open(&deps.holes, None).map_err(|e| format!("the open holes: {e:#}"))?;
    let lines = step_lines(deps, sequence, &here, &holes);
    Ok(Checklist {
        sequence: sequence.id.clone(),
        name: sequence.name.clone(),
        input: sequence.input.clone(),
        roots: roots_offered(found),
        root: here.named.clone(),
        root_label: root_label(here.aggregate),
        trusted,
        steps: lines.iter().map(|line| line.shown(trusted)).collect(),
        output_tail: None,
        problem: None,
    })
}

/// The project's aggregates, read with the `model.toml` the sequence's first generator loaded
/// with (every generator of a project loads with the same one). A sequence whose every step is
/// done by hand has no generator to read them with, and is told so.
pub fn aggregates_of<'s>(
    deps: &'s StatusDeps,
    sequence: &Sequence,
) -> Result<&'s FoundAggregates, String> {
    let first = sequence
        .steps
        .iter()
        .find_map(|step| step.generator.as_deref())
        .ok_or_else(|| no_generator_step_text(sequence))?;
    let generator = deps
        .generators
        .named(first)
        .ok_or_else(|| format!("the project has no generator `{first}`"))?
        .map_err(|problem| problem.to_string())?;
    aggregates_for(deps.sources, &generator)
        .map_err(|stop| crate::domain::inputs::input_stop_text(&stop))
}

/// The root named so (the first the project's `model.toml` finds when `root` is `None`), with
/// its pairs, its record (a record that does not read counts as none: the status never rests on
/// it) and the generations made for other roots.
pub fn root_in_sequence<'s>(
    deps: &StatusDeps,
    found: &'s FoundAggregates,
    sequence: &Sequence,
    root: Option<&str>,
) -> Result<RootInSequence<'s>, String> {
    let (aggregate, named) = match root {
        Some(root) => (
            found
                .named(root)
                .map_err(|stop| found.name_stop_sentence(root, &stop))?,
            root.to_string(),
        ),
        None => first_root(found)?,
    };
    let generations = GenerationsForRoots::read(deps, found, &sequence.input);
    Ok(RootInSequence::of(deps, aggregate, named, &generations))
}

impl<'s> RootInSequence<'s> {
    /// The aggregate, named `named` (as a root input takes it), with its pairs, its record (one
    /// that does not read counts as none) and the generations made for other roots.
    pub fn of(
        deps: &StatusDeps,
        aggregate: &'s Aggregate,
        named: String,
        generations: &GenerationsForRoots,
    ) -> RootInSequence<'s> {
        let record = deps
            .sources
            .records
            .read(&aggregate.feature, &aggregate.name)
            .ok()
            .flatten();
        RootInSequence {
            aggregate,
            named,
            pairs: RootPairs::of(&aggregate.datum()),
            record,
            generations_elsewhere: generations.elsewhere(aggregate),
        }
    }
}

/// The first root in the order `model.toml` finds them, named as the root menu names it (with
/// its feature when two features share the name).
fn first_root(found: &FoundAggregates) -> Result<(&Aggregate, String), String> {
    found
        .aggregates()
        .into_iter()
        .zip(found.menu_values())
        .next()
        .ok_or_else(no_roots_text)
}

/// Each generation the store holds, with the aggregate its root input names (read once per
/// request, so working out many roots reads the store once).
pub struct GenerationsForRoots<'s> {
    roots: Vec<(String, Option<&'s Aggregate>)>,
}

impl<'s> GenerationsForRoots<'s> {
    /// Every generation and the aggregate its `input` names; a generation that names no
    /// aggregate the project has now names none. A store that cannot be read gives none.
    pub fn read(
        deps: &StatusDeps,
        found: &'s FoundAggregates,
        input: &str,
    ) -> GenerationsForRoots<'s> {
        let generations = deps.generations.all().unwrap_or_default();
        GenerationsForRoots {
            roots: generations
                .into_iter()
                .map(|generation| {
                    let root = generation
                        .inputs
                        .get(input)
                        .and_then(|named| found.named(named).ok());
                    (generation.id, root)
                })
                .collect(),
        }
    }

    /// The ids of the generations whose root input names an aggregate other than this one. A
    /// generation that names no aggregate is not among them: when it is not sure, a hole counts.
    fn elsewhere(&self, aggregate: &Aggregate) -> BTreeSet<String> {
        self.roots
            .iter()
            .filter(|(_, root)| root.is_some_and(|other| !std::ptr::eq(other, aggregate)))
            .map(|(id, _)| id.clone())
            .collect()
    }
}

/// Each step's line, in order, each after the status of the one before.
pub fn step_lines(
    deps: &StatusDeps,
    sequence: &Sequence,
    here: &RootInSequence,
    holes: &[OpenHole],
) -> Vec<StepLine> {
    sequence
        .steps
        .iter()
        .enumerate()
        .fold(Vec::new(), |lines: Vec<StepLine>, (index, step)| {
            let before = lines.last().map(|line| (line.number, &line.status));
            let found = step_found(deps, sequence, step, here, holes);
            let line = StepLine {
                number: index + 1,
                name: step.name.clone(),
                key: step.key.clone(),
                generator: step.generator.clone(),
                status: StepStatus::of(before, &found),
                files_there: found
                    .exists
                    .iter()
                    .filter(|(_, there)| *there)
                    .map(|(path, _)| path.clone())
                    .collect(),
                check: found.check,
                command: step.check_args(&here.pairs),
            };
            lines.into_iter().chain([line]).collect()
        })
}

/// What the project says of one step: its files, the holes that hold it back, its check.
fn step_found(
    deps: &StatusDeps,
    sequence: &Sequence,
    step: &Step,
    here: &RootInSequence,
    holes: &[OpenHole],
) -> StepFound {
    let view = deps.sources.view;
    let exists = step
        .exists_paths(&here.pairs)
        .into_iter()
        .map(|path| {
            let there = view.exists(Path::new(&path));
            (path, there)
        })
        .collect();
    StepFound {
        exists,
        holes_open: holes_holding_back(step, here, holes),
        holes: step.done.holes,
        picks_new: picks_new(deps, step, here),
        tables_stale: tables_stale(deps, step, here),
        check: check_state(deps, sequence, step, here),
    }
}

/// The items of the step's `done.picks` input that are new for this root, asked the way the
/// form asks (`pick_offer`): offered, neither made nor left out. None when the step names no
/// picks; a generator that does not load, or an offer that cannot be read, gives none (the
/// form and the plan say why).
///
/// Example: `methods` over Workout with nothing made and nothing left out: `add_entry`,
/// `log_set`.
fn picks_new(deps: &StatusDeps, step: &Step, here: &RootInSequence) -> Vec<String> {
    let Some(picks) = &step.done.picks else {
        return Vec::new();
    };
    let Some(Ok(generator)) = step
        .generator
        .as_deref()
        .and_then(|generator| deps.generators.named(generator))
    else {
        return Vec::new();
    };
    let Some(of) = generator.root_input_of(picks) else {
        return Vec::new();
    };
    let before = Values::default()
        .with_model(of, here.aggregate.datum())
        .with_input(of, &here.aggregate.name);
    pick_offer(deps.sources, &generator, &before, picks)
        .map(|offer| {
            offer
                .items
                .into_iter()
                .filter(|item| item.state == PickState::New)
                .map(|item| item.name)
                .collect()
        })
        .unwrap_or_default()
}

/// What changed in the model since the root's tables were approved, when the step's generator
/// lays out tables and the record's approved tables are for another model. `None` for any other
/// step, a root with no record or no approved tables, or a record for the model as it is.
///
/// Example: tables approved for Workout, then `rpe` added to `Set`: `Set gained rpe` on the
/// storage step.
fn tables_stale(deps: &StatusDeps, step: &Step, here: &RootInSequence) -> Option<String> {
    let generator = deps.generators.named(step.generator.as_deref()?)?.ok()?;
    let lays_out_tables = generator
        .inputs
        .iter()
        .any(|(_, input)| input.lays_out_tables());
    let record = here
        .record
        .as_ref()
        .filter(|record| record.tables.is_some())?;
    match (lays_out_tables, record.age(here.aggregate)) {
        (true, RecordAge::Stale { what_changed }) => Some(what_changed),
        _ => None,
    }
}

/// The files a step covers, sorted and each once: the paths its `exists` names, the files the
/// record says its generator wrote, and the aggregate's own file. A check's result is kept
/// against these.
pub fn covered_files(step: &Step, here: &RootInSequence) -> Vec<String> {
    let written = here
        .record
        .iter()
        .zip(&step.generator)
        .flat_map(|(record, generator)| record.steps.get(generator))
        .flat_map(|run| run.files.iter().cloned());
    let mut files: Vec<String> = step
        .exists_paths(&here.pairs)
        .into_iter()
        .chain(written)
        .chain([forward_slashes(&here.aggregate.file)])
        .collect();
    files.sort();
    files.dedup();
    files
}

/// Each file with holes open that hold the step back, and how many, by file: the holes in the
/// files it covers, and the holes its generator left anywhere, unless they were left for
/// another root. So without a record the holes in files `exists` does not name still count.
///
/// Example: `persistence` names only `ports/workout_repo.rs`, and its generator left 2 holes
/// for Workout in `adapters/sqlite_workout_repo.rs`: `[("…/sqlite_workout_repo.rs", 2)]`,
/// record or not.
pub fn holes_holding_back(
    step: &Step,
    here: &RootInSequence,
    holes: &[OpenHole],
) -> Vec<(String, usize)> {
    holes_of_step(step, here, holes)
        .into_iter()
        .fold(BTreeMap::<String, usize>::new(), |mut counts, hole| {
            *counts.entry(hole.file.clone()).or_default() += 1;
            counts
        })
        .into_iter()
        .collect()
}

/// The holes that hold the step back, in the order given: the holes in the files it covers, and
/// the holes its generator left anywhere, unless they were left for another root. A step done
/// by hand left no hole, so only the holes in its files count.
pub fn holes_of_step<'h>(
    step: &Step,
    here: &RootInSequence,
    holes: &'h [OpenHole],
) -> Vec<&'h OpenHole> {
    let covered = covered_files(step, here);
    let left_by_the_step = |hole: &OpenHole| {
        step.generator.as_ref() == Some(&hole.generator)
            && !here.generations_elsewhere.contains(&hole.generation)
    };
    holes
        .iter()
        .filter(|hole| covered.contains(&hole.file) || left_by_the_step(hole))
        .collect()
}

/// The step's check for the files as they are now: the record's last result for this sequence
/// when it ran this same command and the covered files' fingerprint is still the one it was
/// taken against; `FilesChanged`, naming each file that differs, when the files changed;
/// `NotRun` when the record has none, or one for another command.
fn check_state(
    deps: &StatusDeps,
    sequence: &Sequence,
    step: &Step,
    here: &RootInSequence,
) -> CheckState {
    let Some(command) = step.check_args(&here.pairs) else {
        return CheckState::NotDeclared;
    };
    let kept = here
        .record
        .as_ref()
        .and_then(|record| record.check_of(&sequence.id, &step.key))
        .filter(|kept| kept.command == command);
    let Some(kept) = kept else {
        return CheckState::NotRun;
    };
    let covered = CoveredNow::read(deps, &covered_files(step, here));
    match (covered.as_checked(&kept.covers), kept.result) {
        (false, _) => CheckState::FilesChanged(covered.changed_since(kept)),
        (true, CheckResult::Passed) => CheckState::Passed {
            at: kept.at.clone(),
        },
        (true, CheckResult::Failed) => CheckState::Failed {
            at: kept.at.clone(),
        },
    }
}

/// The covered files as they read now, twice: in the view the checklist reads (the editor's
/// buffers, in the editor) and on disk (what a check runs over).
struct CoveredNow {
    in_view: Vec<(String, FileRead)>,
    on_disk: Vec<(String, FileRead)>,
}

impl CoveredNow {
    fn read(deps: &StatusDeps, files: &[String]) -> CoveredNow {
        CoveredNow {
            in_view: covered_reads(deps.sources.view, files),
            on_disk: covered_reads(deps.on_disk, files),
        }
    }

    /// Whether the files are as the check saw them, both in the view and on disk. The editor's
    /// buffer alone is not enough: a tool may have written the disk under a buffer that still
    /// holds the checked text, and the command line, reading the disk, would not count the
    /// check.
    fn as_checked(&self, covers: &str) -> bool {
        Fingerprint::of(&self.in_view).text() == covers
            && Fingerprint::of(&self.on_disk).text() == covers
    }

    /// Each file that differs from what the check ran over, and where: on disk, only in the
    /// open buffer, on disk under a buffer not reloaded, new to the covered files, or no longer
    /// among them. A record without each file's fingerprint (`each`, written before it was kept)
    /// can still name the files whose buffer and disk differ while one of the two gives the
    /// whole fingerprint; otherwise every covered file is listed as `Unknown`.
    ///
    /// Example: checked over `workout.rs` and `workout_test.rs`, then `workout_test.rs` saved
    /// with a new test: `[workout_test.rs OnDisk]`.
    fn changed_since(&self, kept: &CheckRun) -> Vec<ChangedFile> {
        let named = match kept.each.is_empty() {
            false => [
                self.differing_from_each(&kept.each),
                self.new_since_the_check(&kept.each),
                self.no_longer_covered(&kept.each),
            ]
            .concat(),
            true if Fingerprint::of(&self.on_disk).text() == kept.covers => {
                self.buffer_differs_from_disk(HowChanged::OnlyInTheOpenBuffer)
            }
            true if Fingerprint::of(&self.in_view).text() == kept.covers => {
                self.buffer_differs_from_disk(HowChanged::OnDiskNotReloaded)
            }
            true => Vec::new(),
        };
        match named.is_empty() {
            false => named,
            true => self.every_file_unknown(),
        }
    }

    /// The covered files whose text in the view or on disk gives another fingerprint than
    /// `each` keeps for it.
    fn differing_from_each(&self, each: &BTreeMap<String, String>) -> Vec<ChangedFile> {
        self.in_view
            .iter()
            .zip(&self.on_disk)
            .filter_map(|((path, in_view), (_, on_disk))| {
                let checked = each.get(path)?;
                let matches = |read: &FileRead| Fingerprint::of_one(path, read).text() == checked;
                match (matches(in_view), matches(on_disk)) {
                    (true, true) => None,
                    (false, true) => Some(HowChanged::OnlyInTheOpenBuffer),
                    (true, false) => Some(HowChanged::OnDiskNotReloaded),
                    (false, false) => Some(HowChanged::OnDisk),
                }
                .map(|how| changed(path, how))
            })
            .collect()
    }

    /// The files covered now that the check did not cover.
    fn new_since_the_check(&self, each: &BTreeMap<String, String>) -> Vec<ChangedFile> {
        self.in_view
            .iter()
            .filter(|(path, _)| !each.contains_key(path))
            .map(|(path, _)| changed(path, HowChanged::NewSinceTheCheck))
            .collect()
    }

    /// The files the check covered that it covers no longer.
    fn no_longer_covered(&self, each: &BTreeMap<String, String>) -> Vec<ChangedFile> {
        each.keys()
            .filter(|path| !self.in_view.iter().any(|(covered, _)| covered == *path))
            .map(|path| changed(path, HowChanged::NoLongerCovered))
            .collect()
    }

    /// The files whose text in the view differs from the disk's, told as `how`.
    fn buffer_differs_from_disk(&self, how: HowChanged) -> Vec<ChangedFile> {
        self.in_view
            .iter()
            .zip(&self.on_disk)
            .filter(|((_, in_view), (_, on_disk))| in_view != on_disk)
            .map(|((path, _), _)| changed(path, how))
            .collect()
    }

    fn every_file_unknown(&self) -> Vec<ChangedFile> {
        self.in_view
            .iter()
            .map(|(path, _)| changed(path, HowChanged::Unknown))
            .collect()
    }
}

fn changed(path: &str, how: HowChanged) -> ChangedFile {
    ChangedFile {
        path: path.to_string(),
        how,
    }
}

/// What each of these files reads as now: its text, or that it is missing, or that it is there
/// but does not read as text.
pub fn covered_reads(view: &dyn CodebaseView, files: &[String]) -> Vec<(String, FileRead)> {
    files
        .iter()
        .map(|file| {
            let path = Path::new(file);
            let read = match view.text(path) {
                Ok(text) => FileRead::Text(text),
                Err(_) if view.exists(path) => FileRead::Unreadable,
                Err(_) => FileRead::Missing,
            };
            (file.clone(), read)
        })
        .collect()
}

/// Every aggregate as the window's root picker offers it, in the order `model.toml` finds them.
fn roots_offered(found: &FoundAggregates) -> Vec<RootOffered> {
    found
        .aggregates()
        .into_iter()
        .map(|aggregate| RootOffered {
            name: aggregate.name.clone(),
            feature: aggregate.feature.clone(),
        })
        .collect()
}

// The status's text.

/// `workouts · Workout`.
pub fn root_label(aggregate: &Aggregate) -> String {
    format!("{} · {}", aggregate.feature, aggregate.name)
}

/// `the sequence `stash` has no step with a generator, so nothing reads …`.
fn no_generator_step_text(sequence: &Sequence) -> String {
    format!(
        "the sequence `{}` has no step with a generator, so nothing reads the project's \
         model.toml for it (give one step a generator)",
        sequence.id
    )
}

/// What a project with no aggregates is told, by the checklist and the status.
pub fn no_roots_text() -> String {
    "the project has no aggregates yet: model.toml finds no root (spellbook model lists them)"
        .into()
}
