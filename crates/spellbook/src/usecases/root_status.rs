//! The status of one root, as the editor's status buffer and `spellbook status` show it: where
//! the root stands in every sequence, the holes under each step, what Enter does on each step,
//! and every other root's progress. Worked out from the project on every request; nothing is
//! written.

use std::cmp::Reverse;
use std::ops::Range;
use std::path::Path;

use chrono::{DateTime, FixedOffset};

use crate::domain::aggregate::Aggregate;
use crate::domain::aggregate_record::{AggregateRecord, record_problem_text};
use crate::domain::aggregate_text::not_an_aggregate_text;
use crate::domain::next_step::{
    NextPlace, NextStep, NextWhy, all_done_next_text, checks_not_trusted_text, next_text,
};
use crate::domain::open_hole_places::placeholder_span;
use crate::domain::record::OpenHole;
use crate::domain::sequence::{SEQUENCES_DIR, Sequence, SequenceProblem, Step};
use crate::domain::step_status::{
    CheckState, Enter, FlowShown, HoleNotes, HoleShown, NotYet, PlaceholderPlace, RootProgress,
    RootStatus, RootSummary, StartOffered, StepLine, StepStatus, StepWithHoles, Trusted,
    done_step_text, waits_step_text,
};
use crate::usecases::find_aggregates::FoundAggregates;
use crate::usecases::open_holes::holes_still_open;
use crate::usecases::sequence_status::{
    GenerationsForRoots, RootInSequence, StatusDeps, aggregates_of, covered_files, holes_of_step,
    no_roots_text, root_label, step_lines,
};

/// What the status is asked for: a root by name (`Workout`, or `workouts::Workout`), and the
/// file the person is in, as a path from the project's root. Either may be missing.
///
/// `if_no_root_in_file` says what happens when no root belongs to the file: the status of
/// another root, or a stop.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatusAsked {
    pub root: Option<String>,
    pub file: Option<String>,
    pub if_no_root_in_file: IfNoRootInFile,
}

/// What a status asked from a file gives when no root belongs to that file.
///
/// Example: asked from `main.rs`, which no root covers, [`IfNoRootInFile::ShowAnother`] shows
/// the root worked on last, and [`IfNoRootInFile::Stop`] stops with `no root belongs to main.rs`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum IfNoRootInFile {
    /// The root worked on last, else the first not done, else the first: for a caller that
    /// shows the status (the status command, the editor's status window).
    #[default]
    ShowAnother,
    /// A stop, for a caller that acts on the root (a lens, a lightbulb line), so it never acts
    /// on a root the person is not looking at.
    Stop,
}

/// The status of the root asked for, over every sequence that loads. `trusted` says whether the
/// editor may run the checks (the command line passes [`Trusted::Yes`]). An error is the
/// sentence to stop with: the root asked for has no aggregate, or the project's model does not
/// read.
///
/// Story: (1) the sequences that load, and the generator one of them starts a new root with;
/// (2) the project's roots, or a status that says there are none; (3) every root's steps in
/// every sequence, worked out once; (4) the root shown: the one asked for, else the one the
/// file belongs to, else the one worked on last, else the first not done, else the first;
/// (5) its steps with their holes and what Enter does, and every root summarised.
///
/// Example: asked from `workout_repo.rs` with Workout's use cases half done, the status shows
/// Workout, `2 of 4 steps done`, and lists Routine and Exercise under it with their progress.
pub fn root_status(
    deps: &StatusDeps,
    sequences: &[Result<Sequence, SequenceProblem>],
    asked: &StatusAsked,
    trusted: Trusted,
) -> Result<RootStatus, String> {
    let flows = LoadedFlows::of(sequences);
    let start = start_offered(deps, &flows.loaded);
    let Some(first) = flows.loaded.first() else {
        return Ok(nothing_to_show(no_sequences_text(), &flows, start, trusted));
    };
    let found = aggregates_of(deps, first)?;
    if found.aggregates().is_empty() {
        return Ok(nothing_to_show(no_roots_text(), &flows, start, trusted));
    }
    let holes =
        holes_still_open(&deps.holes, None).map_err(|e| format!("the open holes: {e:#}"))?;
    let roots = every_root(deps, found, &flows.loaded, &holes);
    let shown = root_shown(found, &roots, asked)?;
    let root = &roots[shown];
    let progress = root.progress(trusted);
    Ok(RootStatus {
        root: Some(root.named.clone()),
        feature: Some(root.aggregate.feature.clone()),
        label: root_label(root.aggregate),
        headline: progress.headline_text(&root.aggregate.name),
        done: progress.all_done(),
        trusted,
        problem: problem_of(deps, found, root.aggregate, asked).or(flows.problem.clone()),
        flows: root
            .in_flows
            .iter()
            .map(|in_flow| in_flow.shown(deps, &holes, trusted))
            .collect(),
        roots: roots_summarised(&roots, shown, trusted),
        start,
        next: next_of(root, deps, &holes, trusted),
    })
}

/// The sequences that load, in file-name order, and the first one's problem when one does not.
struct LoadedFlows<'q> {
    loaded: Vec<&'q Sequence>,
    problem: Option<String>,
}

impl<'q> LoadedFlows<'q> {
    fn of(sequences: &'q [Result<Sequence, SequenceProblem>]) -> LoadedFlows<'q> {
        LoadedFlows {
            loaded: sequences
                .iter()
                .filter_map(|loaded| loaded.as_ref().ok())
                .collect(),
            problem: sequences
                .iter()
                .find_map(|loaded| loaded.as_ref().err())
                .map(ToString::to_string),
        }
    }
}

/// The generator the first sequence that names one starts a new root with, labelled with its
/// name from the pack (its id when it does not load).
fn start_offered(deps: &StatusDeps, flows: &[&Sequence]) -> Option<StartOffered> {
    let generator = flows.iter().find_map(|flow| flow.start.clone())?;
    let label = match deps.generators.named(&generator) {
        Some(Ok(loaded)) => loaded.name,
        _ => generator.clone(),
    };
    Some(StartOffered { generator, label })
}

/// The status of a project with no root to show: why, in the headline.
fn nothing_to_show(
    headline: String,
    flows: &LoadedFlows,
    start: Option<StartOffered>,
    trusted: Trusted,
) -> RootStatus {
    RootStatus {
        root: None,
        feature: None,
        label: String::new(),
        headline,
        done: false,
        trusted,
        problem: flows.problem.clone(),
        flows: Vec::new(),
        roots: Vec::new(),
        start,
        next: None,
    }
}

/// One root with its steps in every sequence, worked out once for both the root shown and the
/// list of roots.
struct RootWorkedOut<'s> {
    /// As a root input takes it.
    named: String,
    aggregate: &'s Aggregate,
    in_flows: Vec<RootInFlow<'s>>,
    /// The latest time its record holds, among its steps' and its checks' times.
    last_worked_on: Option<DateTime<FixedOffset>>,
}

/// One root in one sequence: the root's pairs and record, and each step's line.
struct RootInFlow<'s> {
    flow: &'s Sequence,
    here: RootInSequence<'s>,
    lines: Vec<StepLine>,
}

impl<'s> RootWorkedOut<'s> {
    /// The aggregate, named as a root input takes it, worked out in every flow (each with the
    /// generations read once for that flow's input).
    fn of(
        deps: &StatusDeps,
        aggregate: &'s Aggregate,
        named: String,
        flows: &[FlowWithGenerations<'s>],
        holes: &[OpenHole],
    ) -> RootWorkedOut<'s> {
        let in_flows: Vec<RootInFlow<'s>> = flows
            .iter()
            .map(|with| {
                let here = RootInSequence::of(deps, aggregate, named.clone(), &with.generations);
                let lines = step_lines(deps, with.flow, &here, holes);
                RootInFlow {
                    flow: with.flow,
                    here,
                    lines,
                }
            })
            .collect();
        let last_worked_on = in_flows
            .first()
            .and_then(|in_flow| in_flow.here.record.as_ref())
            .and_then(last_worked_on);
        RootWorkedOut {
            named,
            aggregate,
            in_flows,
            last_worked_on,
        }
    }

    /// How far the root is through every step of every flow.
    fn progress(&self, trusted: Trusted) -> RootProgress<'_> {
        let lines = self
            .in_flows
            .iter()
            .flat_map(|in_flow| &in_flow.lines)
            .collect();
        RootProgress::of(lines, trusted)
    }

    /// Whether the file (a path from the project's root) is one a step of this root covers:
    /// the aggregate's own file, a file its record says a step wrote, or a file a step's
    /// `exists` names for it.
    fn covers(&self, file: &str) -> bool {
        self.in_flows.iter().any(|in_flow| {
            in_flow
                .flow
                .steps
                .iter()
                .any(|step| covered_files(step, &in_flow.here).iter().any(|f| f == file))
        })
    }

    fn all_done(&self) -> bool {
        self.progress(Trusted::Yes).all_done()
    }

    /// The flow the step line belongs to.
    fn flow_of(&self, line: &StepLine) -> Option<&RootInFlow<'s>> {
        self.in_flows
            .iter()
            .find(|in_flow| in_flow.lines.iter().any(|each| std::ptr::eq(each, line)))
    }
}

impl RootInFlow<'_> {
    /// The root's steps in this flow, each with the holes that hold it back and what Enter does
    /// on it.
    fn shown(&self, deps: &StatusDeps, holes: &[OpenHole], trusted: Trusted) -> FlowShown {
        let steps = self
            .flow
            .steps
            .iter()
            .zip(&self.lines)
            .map(|(step, line)| self.step_shown(deps, step, line, holes, trusted))
            .collect();
        FlowShown {
            id: self.flow.id.clone(),
            name: self.flow.name.clone(),
            input: self.flow.input.clone(),
            steps,
        }
    }

    fn step_shown(
        &self,
        deps: &StatusDeps,
        step: &Step,
        line: &StepLine,
        holes: &[OpenHole],
        trusted: Trusted,
    ) -> StepWithHoles {
        let held_back_by = holes_of_step(step, &self.here, holes)
            .into_iter()
            .map(|hole| hole_shown(deps, hole, holes))
            .collect();
        StepWithHoles::of(
            line.shown_with(trusted, HoleNotes::ListedApart),
            held_back_by,
            enter_of(step, line, self),
        )
    }
}

/// What to do next on the root: its first step not done, said and as an action, or that all is
/// done. `None` when the root has no steps.
///
/// Example: Aggregate with Domain model done and Persistence holding 2 open holes says
/// `Aggregate: 1 of 4 done · Persistence: 2 holes open` and goes to the first of them.
fn next_of(
    root: &RootWorkedOut,
    deps: &StatusDeps,
    holes: &[OpenHole],
    trusted: Trusted,
) -> Option<NextStep> {
    let progress = root.progress(trusted);
    let Some(line) = progress.first_not_done() else {
        return progress.all_done().then(|| all_done_next(root));
    };
    let in_flow = root.flow_of(line)?;
    let step = in_flow.flow.steps.get(line.number - 1)?;
    let why = why_of(line, trusted);
    let action = match &why {
        NextWhy::HolesOpen(_) => first_hole_of(step, in_flow, deps, holes),
        NextWhy::RunCheck | NextWhy::CheckFailed => Some(check_of(root, in_flow, line)),
        NextWhy::NotTrusted => Some(Enter::Say(checks_not_trusted_text())),
        _ => None,
    };
    Some(NextStep {
        text: next_text(&place_of(in_flow, line), &why),
        action: action.unwrap_or_else(|| enter_of(step, line, in_flow)),
    })
}

/// Where the step is in its flow, and how far the flow is.
fn place_of<'f>(in_flow: &'f RootInFlow, line: &'f StepLine) -> NextPlace<'f> {
    NextPlace {
        flow: &in_flow.flow.name,
        step: &line.name,
        number: line.number,
        total: in_flow.lines.len(),
        done: in_flow
            .lines
            .iter()
            .filter(|each| each.status == StepStatus::Done)
            .count(),
    }
}

/// Run the step's check, as `spellbook.check` takes it.
fn check_of(root: &RootWorkedOut, in_flow: &RootInFlow, line: &StepLine) -> Enter {
    Enter::Check {
        sequence: in_flow.flow.id.clone(),
        root: root.named.clone(),
        step: line.number,
    }
}

/// Every flow done: say so, and open the status.
fn all_done_next(root: &RootWorkedOut) -> NextStep {
    let flows: Vec<&str> = root
        .in_flows
        .iter()
        .map(|in_flow| in_flow.flow.name.as_str())
        .collect();
    NextStep {
        text: all_done_next_text(&flows),
        action: Enter::Status {
            root: root.named.clone(),
        },
    }
}

/// Why the step is not done yet: the first reason its status lists (the status orders them:
/// missing, stale, holes, picks, check). A check that may not run in an untrusted project is
/// told as `NotTrusted`.
fn why_of(line: &StepLine, trusted: Trusted) -> NextWhy {
    let StepStatus::Partial(reasons) = &line.status else {
        return match &line.status {
            StepStatus::Waits {
                tables_stale: Some(_),
                ..
            } => NextWhy::TablesStale,
            _ => NextWhy::NotStarted,
        };
    };
    match reasons.first() {
        Some(NotYet::Missing(path)) => NextWhy::Missing(path.clone()),
        Some(NotYet::TablesStale { .. }) => NextWhy::TablesStale,
        Some(NotYet::HolesOpen { .. }) => NextWhy::HolesOpen(
            reasons
                .iter()
                .map(|reason| match reason {
                    NotYet::HolesOpen { count, .. } => *count,
                    _ => 0,
                })
                .sum(),
        ),
        Some(NotYet::PickNew(name)) => NextWhy::PickNew(name.clone()),
        Some(NotYet::Check(_)) if trusted == Trusted::No => NextWhy::NotTrusted,
        Some(NotYet::Check(CheckState::Failed { .. })) => NextWhy::CheckFailed,
        Some(NotYet::Check(_)) | None => NextWhy::RunCheck,
    }
}

/// Where the step's first open hole stands now; `None` when none is open.
fn first_hole_of(
    step: &Step,
    in_flow: &RootInFlow,
    deps: &StatusDeps,
    holes: &[OpenHole],
) -> Option<Enter> {
    let first = holes_of_step(step, &in_flow.here, holes)
        .into_iter()
        .next()?;
    let shown = hole_shown(deps, first, holes);
    Some(Enter::Hole {
        path: shown.file,
        line: shown.line,
        column: shown.column,
    })
}

/// A flow, with the generations its root input names, read once for every root.
struct FlowWithGenerations<'s> {
    flow: &'s Sequence,
    generations: GenerationsForRoots<'s>,
}

/// Every root, in the order `model.toml` finds them, with its steps in every flow. The menu
/// names and the generations are worked out once, so the work grows with the number of roots,
/// not with its square.
fn every_root<'s>(
    deps: &StatusDeps,
    found: &'s FoundAggregates,
    flows: &[&'s Sequence],
    holes: &[OpenHole],
) -> Vec<RootWorkedOut<'s>> {
    let flows: Vec<FlowWithGenerations<'s>> = flows
        .iter()
        .map(|flow| FlowWithGenerations {
            flow,
            generations: GenerationsForRoots::read(deps, found, &flow.input),
        })
        .collect();
    found
        .aggregates()
        .into_iter()
        .zip(found.menu_values())
        .map(|(aggregate, named)| RootWorkedOut::of(deps, aggregate, named, &flows, holes))
        .collect()
}

/// The latest of the times a record holds for its steps and its checks. Times are compared as
/// times, so `08:00-05:00` is after `10:00+00:00`; one that does not read is left out.
fn last_worked_on(record: &AggregateRecord) -> Option<DateTime<FixedOffset>> {
    let steps = record.steps.values().map(|run| run.at.as_str());
    let checks = record
        .checks
        .values()
        .flat_map(|runs| runs.values())
        .map(|run| run.at.as_str());
    steps
        .chain(checks)
        .filter_map(|at| DateTime::parse_from_rfc3339(at).ok())
        .max()
}

/// Which root is shown, as its place in `roots`: the one asked for by name; else the one the
/// file belongs to; else the one whose record holds the latest time; else the first not done;
/// else the first.
fn root_shown(
    found: &FoundAggregates,
    roots: &[RootWorkedOut],
    asked: &StatusAsked,
) -> Result<usize, String> {
    if let Some(name) = &asked.root {
        let aggregate = found
            .named(name)
            .map_err(|stop| found.name_stop_sentence(name, &stop))?;
        return Ok(roots
            .iter()
            .position(|root| std::ptr::eq(root.aggregate, aggregate))
            .unwrap_or(0));
    }
    let of_the_file = asked.file.as_deref().and_then(|file| {
        let covering = roots
            .iter()
            .enumerate()
            .filter(|(_, root)| root.covers(file));
        worked_on_last(covering.clone()).or_else(|| covering.map(|(place, _)| place).next())
    });
    if asked.if_no_root_in_file == IfNoRootInFile::Stop && of_the_file.is_none() {
        return Err(no_root_in_file_text(
            asked.file.as_deref().unwrap_or_default(),
        ));
    }
    let worked_on_last = || worked_on_last(roots.iter().enumerate());
    let first_not_done = || roots.iter().position(|root| !root.all_done());
    Ok(of_the_file
        .or_else(worked_on_last)
        .or_else(first_not_done)
        .unwrap_or(0))
}

fn no_root_in_file_text(file: &str) -> String {
    format!("no root belongs to {file}")
}

/// Among these roots (each with its place), the place of the one whose record holds the latest
/// time; `None` when none has a time. Two at the same time: the first.
fn worked_on_last<'r, 's: 'r>(
    roots: impl Iterator<Item = (usize, &'r RootWorkedOut<'s>)>,
) -> Option<usize> {
    roots
        .filter_map(|(place, root)| root.last_worked_on.map(|at| (at, Reverse(place))))
        .max()
        .map(|(_, Reverse(place))| place)
}

/// What the person must read about the root as a whole: its record does not read, or the file
/// asked about is matched by `roots` but does not read as an aggregate.
fn problem_of(
    deps: &StatusDeps,
    found: &FoundAggregates,
    aggregate: &Aggregate,
    asked: &StatusAsked,
) -> Option<String> {
    let record = deps
        .sources
        .records
        .read(&aggregate.feature, &aggregate.name)
        .err()
        .map(|problem| record_problem_text(&problem));
    let file = asked.file.as_deref().and_then(|file| {
        found
            .not_aggregates()
            .into_iter()
            .find(|(path, _)| *path == Path::new(file))
            .map(|(_, why)| file_not_a_root_text(file, &not_an_aggregate_text(why)))
    });
    record.or(file)
}

/// The hole where its placeholder stands now, its columns counted in characters from 1. Holes
/// with the same placeholder on one line (`fn f(a: (), b: ())`) take its matches in turn, in
/// the order `holes` lists them. When the line cannot be read or no longer holds the
/// placeholder, it is said to start the line and run as long as the placeholder.
fn hole_shown(deps: &StatusDeps, hole: &OpenHole, holes: &[OpenHole]) -> HoleShown {
    let earlier_on_the_row = holes
        .iter()
        .take_while(|other| !std::ptr::eq(*other, hole))
        .filter(|other| {
            other.file == hole.file
                && other.line == hole.line
                && other.placeholder == hole.placeholder
        })
        .count();
    let row = deps
        .sources
        .view
        .text(Path::new(&hole.file))
        .ok()
        .and_then(|text| {
            let index = usize::try_from(hole.line.checked_sub(1)?).ok()?;
            text.lines().nth(index).map(str::to_string)
        });
    let (column, end_column) = row
        .as_deref()
        .and_then(|row| {
            let span = nth_placeholder_span(hole, row, earlier_on_the_row)?;
            let column = row[..span.start].chars().count() + 1;
            Some((column, column + row[span].chars().count()))
        })
        .unwrap_or((1, 1 + hole.placeholder.chars().count()));
    let place = PlaceholderPlace {
        line: hole.line,
        column,
        end_column,
    };
    HoleShown::at(&hole.name, &hole.kind, &hole.file, place)
}

/// Where the placeholder stands on the row the `nth` time (from 0), each match looked for after
/// the one before.
fn nth_placeholder_span(hole: &OpenHole, row: &str, nth: usize) -> Option<Range<usize>> {
    (0..nth).try_fold(placeholder_span(hole, row)?, |before, _| {
        let after = placeholder_span(hole, &row[before.end..])?;
        Some(after.start + before.end..after.end + before.end)
    })
}

/// What Enter does on a step: a done step and a waiting one only say so, except a waiting step
/// whose tables are stale, which opens its generator's form (running it again is the way out);
/// a step done by hand opens its first file that is there (else the first it names); any other
/// step opens its generator's form with the root given.
fn enter_of(step: &Step, line: &StepLine, in_flow: &RootInFlow) -> Enter {
    match (&line.status, &step.generator) {
        (StepStatus::Done, _) => Enter::Say(done_step_text(line.number, &line.name)),
        (
            StepStatus::Waits {
                on,
                tables_stale: None,
            },
            _,
        )
        | (StepStatus::Waits { on, .. }, None) => Enter::Say(waits_step_text(&line.name, *on)),
        (_, Some(generator)) => Enter::Form {
            generator: generator.clone(),
            given: [(in_flow.flow.input.clone(), in_flow.here.named.clone())].into(),
        },
        (_, None) => Enter::File {
            path: line
                .files_there
                .first()
                .cloned()
                .or_else(|| step.exists_paths(&in_flow.here.pairs).into_iter().next())
                .unwrap_or_default(),
            line: 1,
        },
    }
}

/// Every root summarised, in the order the status lists them: not done and worked on (latest
/// first), then not done and never worked on, then done, each group in the order `model.toml`
/// finds them.
fn roots_summarised(roots: &[RootWorkedOut], shown: usize, trusted: Trusted) -> Vec<RootSummary> {
    let mut places: Vec<usize> = (0..roots.len()).collect();
    places.sort_by_key(|place| ListedOrder::of(&roots[*place], *place));
    places
        .into_iter()
        .map(|place| root_summary(&roots[place], place == shown, trusted))
        .collect()
}

/// Where a root goes in the list of roots: its group first, then the latest worked on first,
/// then the order `model.toml` finds them (its place among the roots).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct ListedOrder {
    group: ListedGroup,
    latest_first: Reverse<Option<DateTime<FixedOffset>>>,
    place: usize,
}

impl ListedOrder {
    fn of(root: &RootWorkedOut, place: usize) -> ListedOrder {
        let group = match (root.all_done(), root.last_worked_on) {
            (false, Some(_)) => ListedGroup::WorkedOn,
            (false, None) => ListedGroup::NotWorkedOn,
            (true, _) => ListedGroup::Done,
        };
        ListedOrder {
            group,
            latest_first: Reverse(root.last_worked_on),
            place,
        }
    }
}

/// Which group a root is listed in, first group first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ListedGroup {
    WorkedOn,
    NotWorkedOn,
    Done,
}

fn root_summary(root: &RootWorkedOut, shown: bool, trusted: Trusted) -> RootSummary {
    let progress = root.progress(trusted);
    RootSummary {
        name: root.named.clone(),
        feature: root.aggregate.feature.clone(),
        label: root_label(root.aggregate),
        mark: progress.mark(),
        progress: progress.progress_text(),
        shown,
    }
}

// The status's text.

fn no_sequences_text() -> String {
    format!("the project has no sequence that loads: a pack keeps its steps under {SEQUENCES_DIR}/")
}

/// `src/features/plans/domain/plan.rs does not read as an aggregate: holds two roots, …`.
fn file_not_a_root_text(file: &str, why: &str) -> String {
    format!("{file} does not read as an aggregate: {why}")
}
