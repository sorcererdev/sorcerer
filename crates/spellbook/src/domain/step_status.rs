//! Where a root stands in a sequence: each step's status, worked out from the project every
//! time it is asked (the files, the open holes, the check's last result against the files as
//! they are now), and the checklist that shows it, as the editor's window and `spellbook steps`
//! draw it.
//!
//! ```text
//! Aggregate   workouts · Workout
//!
//!   ✔ 1  Domain model      workout.rs
//!   ◐ 2  Persistence       workout_repo.rs
//!          2 holes open in src/features/workouts/adapters/sqlite_workout_repo.rs
//!          check not run
//!   ○ 3  Use cases         waits for step 2
//! ```

use std::collections::BTreeMap;

use serde::Serialize;

use crate::domain::next_step::NextStep;
use crate::domain::sequence::HolesRule;

/// A step's status. The record never says a step is done: only the files, the holes and a check
/// that passed for the files as they are now do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepStatus {
    Done,
    /// Some of its files exist; each reason it is not done yet.
    Partial(Vec<NotYet>),
    /// None of its files exists.
    NotStarted,
    /// The step before it (numbered from 1) is not done. When the step lays out the root's
    /// tables and the model changed since they were approved, what changed: the files the step
    /// owns are written for the old model and may keep the step before from passing, so the
    /// status says to run this step again even while it waits.
    Waits {
        on: usize,
        tables_stale: Option<String>,
    },
}

/// One reason a started step is not done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotYet {
    /// A file `exists` names is not there.
    Missing(String),
    /// Holes open in one of the files the step covers.
    HolesOpen { path: String, count: usize },
    /// The check did not pass for the files as they are now.
    Check(CheckState),
    /// An item of the step's picks input that is neither made nor left out.
    PickNew(String),
    /// The step lays out the root's tables, and the model changed since they were approved:
    /// what changed (`Set gained rpe`).
    TablesStale { what_changed: String },
}

/// What is known of a step's check for the files as they are now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckState {
    /// It passed at this time (RFC 3339), and no covered file changed since.
    Passed { at: String },
    /// It failed at this time, and no covered file changed since.
    Failed { at: String },
    /// It never ran (or its result is not in the record).
    NotRun,
    /// It ran, but a covered file changed since: each one, and where it differs.
    FilesChanged(Vec<ChangedFile>),
    /// The step names no check.
    NotDeclared,
}

/// A covered file that no longer reads as the check saw it, by its path from the project's root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: String,
    pub how: HowChanged,
}

/// Where a covered file differs from the text the check ran over.
///
/// Example: the check passed, then the person typed in `workout.rs` without saving. The disk
/// still holds what the check ran over, so `workout.rs` is `OnlyInTheOpenBuffer`; once saved, it
/// is `OnDisk` until the check runs again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HowChanged {
    /// The file on disk differs from what the check ran over.
    OnDisk,
    /// The disk still holds what the check ran over, but the editor's buffer of the file
    /// differs from it. The command line reads the disk, so there the check still counts.
    OnlyInTheOpenBuffer,
    /// The disk differs from what the check ran over, but the editor's buffer still holds the
    /// checked text: a tool wrote the file and the editor did not reload it.
    OnDiskNotReloaded,
    /// The check did not cover the file; it is covered now (a step's files grew).
    NewSinceTheCheck,
    /// The check covered the file; it is not covered now (a step's files shrank).
    NoLongerCovered,
    /// The record is from before each file's fingerprint was kept, so which file changed is not
    /// known.
    Unknown,
}

impl CheckState {
    /// Whether the check keeps the step from done: it did not pass, and there is one.
    fn holds_back(&self) -> bool {
        !matches!(self, CheckState::Passed { .. } | CheckState::NotDeclared)
    }
}

/// What the project says of one started step: whether each of its files exists, the open holes
/// in the files it covers, whether those count, and its check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepFound {
    /// Each path `exists` names, and whether it is there.
    pub exists: Vec<(String, bool)>,
    /// Each covered file with holes open, and how many.
    pub holes_open: Vec<(String, usize)>,
    pub holes: HolesRule,
    /// The new items of the step's `done.picks` input (none when the step names none).
    pub picks_new: Vec<String>,
    /// What changed in the model since the tables the step laid out were approved; `None`
    /// when the step lays out no tables, or the record's tables are for the model as it is.
    pub tables_stale: Option<String>,
    pub check: CheckState,
}

impl StepStatus {
    /// The status of a step from what the project says of it, after the step before it (its
    /// number and status; `None` for the first step).
    ///
    /// Example: with step 1 partial, step 2 `Waits { on: 1, .. }` whatever its files say (and
    /// what changed in the model, when its tables are stale); with step 1 done and none of step
    /// 2's files there, `NotStarted`.
    pub fn of(before: Option<(usize, &StepStatus)>, found: &StepFound) -> StepStatus {
        if let Some((number, status)) = before
            && *status != StepStatus::Done
        {
            return StepStatus::Waits {
                on: number,
                tables_stale: found.tables_stale.clone(),
            };
        }
        if found.exists.iter().all(|(_, there)| !there) {
            return StepStatus::NotStarted;
        }
        let missing = found
            .exists
            .iter()
            .filter(|(_, there)| !there)
            .map(|(path, _)| NotYet::Missing(path.clone()));
        let holes = found
            .holes_open
            .iter()
            .filter(|_| found.holes == HolesRule::NoneOpen)
            .map(|(path, count)| NotYet::HolesOpen {
                path: path.clone(),
                count: *count,
            });
        let picks = found.picks_new.iter().cloned().map(NotYet::PickNew);
        let stale = found
            .tables_stale
            .iter()
            .map(|what_changed| NotYet::TablesStale {
                what_changed: what_changed.clone(),
            });
        let check = found
            .check
            .holds_back()
            .then(|| NotYet::Check(found.check.clone()));
        let reasons: Vec<NotYet> = missing
            .chain(stale)
            .chain(holes)
            .chain(picks)
            .chain(check)
            .collect();
        match reasons.is_empty() {
            true => StepStatus::Done,
            false => StepStatus::Partial(reasons),
        }
    }

    /// The word the reply and the drawing use: `done`, `partial`, `not started` or `waits`.
    pub fn word(&self) -> &'static str {
        match self {
            StepStatus::Done => "done",
            StepStatus::Partial(_) => "partial",
            StepStatus::NotStarted => "not started",
            StepStatus::Waits { .. } => "waits",
        }
    }

    /// The mark beside the step: ✔ done, ◐ partial, ○ not started or waiting.
    pub fn mark(&self) -> &'static str {
        match self {
            StepStatus::Done => "✔",
            StepStatus::Partial(_) => "◐",
            StepStatus::NotStarted | StepStatus::Waits { .. } => "○",
        }
    }
}

/// Whether the editor's server may run a project's checks: the project is on the user's trust
/// list. The command line always may (typing the command is the consent).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trusted {
    Yes,
    No,
}

/// One step as the checklist shows it: what the server built, so the editors only draw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StepShown {
    /// From 1.
    pub number: usize,
    pub name: String,
    /// What keys the step's check in the record: its generator, or its id when done by hand.
    pub key: String,
    /// `None` (null) for a step done by hand.
    pub generator: Option<String>,
    /// `done`, `partial`, `not started` or `waits`.
    pub status: &'static str,
    pub mark: &'static str,
    /// The names of the step's files that exist, joined by ` · ` (empty when none does).
    pub line: String,
    /// Each reason the step is not done, one line each (`missing …`, `2 holes open in …`,
    /// `check not run`), or `waits for step 1`.
    pub notes: Vec<String>,
    /// The step's check; `None` when it names none, or while it waits.
    pub check: Option<CheckShown>,
}

/// A step's check as the checklist shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckShown {
    /// `passed`, `failed`, `not run` or `files changed`.
    pub state: &'static str,
    /// When it last ran (RFC 3339), for `passed` and `failed`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// The command, its arguments joined by spaces (`make test`).
    pub command: String,
}

/// What one step is, for the checklist: its place, its status, its files and its check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepLine {
    pub number: usize,
    pub name: String,
    pub key: String,
    pub generator: Option<String>,
    pub status: StepStatus,
    /// The paths `exists` names that are there.
    pub files_there: Vec<String>,
    pub check: CheckState,
    /// The check's arguments, filled; `None` when the step names no check.
    pub command: Option<Vec<String>>,
}

impl StepLine {
    /// The step as the checklist shows it. An untrusted project's `check not run` says how to
    /// let the editor run it.
    ///
    /// Example: a partial step whose check has not run, in a project not trusted, has the note
    /// `check not run: trust this project (spellbook trust) to let the editor run make test`.
    pub fn shown(&self, trusted: Trusted) -> StepShown {
        self.shown_with(trusted, HoleNotes::Counted)
    }

    /// The step as the checklist shows it, with or without the `2 holes open in …` notes (the
    /// status lists the holes themselves under the step instead).
    pub fn shown_with(&self, trusted: Trusted, hole_notes: HoleNotes) -> StepShown {
        let command = self.command.as_deref().map(command_text);
        let told = NoteTold {
            trusted,
            command: command.as_deref(),
            step: &self.name,
        };
        let notes = match &self.status {
            StepStatus::Waits { on, tables_stale } => {
                [waits_text(*on)]
                    .into_iter()
                    .chain(tables_stale.iter().map(|what_changed| {
                        waiting_tables_stale_text(what_changed, &self.name, *on)
                    }))
                    .collect()
            }
            StepStatus::Partial(reasons) => reasons
                .iter()
                .filter(|reason| {
                    hole_notes == HoleNotes::Counted || !matches!(reason, NotYet::HolesOpen { .. })
                })
                .map(|reason| not_yet_text(reason, &told))
                .collect(),
            StepStatus::Done | StepStatus::NotStarted => Vec::new(),
        };
        let check = match (&self.status, command) {
            (StepStatus::Waits { .. }, _) | (_, None) => None,
            (_, Some(command)) => Some(check_shown(&self.check, command)),
        };
        StepShown {
            number: self.number,
            name: self.name.clone(),
            key: self.key.clone(),
            generator: self.generator.clone(),
            status: self.status.word(),
            mark: self.status.mark(),
            line: files_line(&self.files_there),
            notes,
            check,
        }
    }
}

/// Whether a step's notes count its open holes (`2 holes open in …`), as the checklist's do, or
/// leave them to the holes listed under the step, as the status's do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoleNotes {
    Counted,
    ListedApart,
}

/// A root a sequence can be walked over, as the window's root picker offers it. The picker
/// passes `name` back, or `feature::name` when two features share the name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RootOffered {
    pub name: String,
    pub feature: String,
}

/// The checklist of one root in one sequence: the reply of `spellbook.steps` and `spellbook
/// steps --json`, and what the drawing draws. All its text is built here, not in the editors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Checklist {
    /// The sequence's id.
    pub sequence: String,
    pub name: String,
    /// The input each step's generator takes the root by.
    pub input: String,
    /// Every root, in the order the project's `model.toml` finds them.
    pub roots: Vec<RootOffered>,
    /// The root shown: as it was asked for, or the first of `roots` when none was.
    pub root: String,
    /// The root as the drawing's head names it: `workouts · Workout`. Not in the reply: the
    /// window builds its head from `roots`.
    #[serde(skip)]
    pub root_label: String,
    /// Whether the editor's server may run the checks here.
    #[serde(serialize_with = "trusted_as_flag")]
    pub trusted: Trusted,
    pub steps: Vec<StepShown>,
    /// The last lines of a check that failed (at most 40), right after it ran; never kept.
    pub output_tail: Option<Vec<String>>,
    /// A sentence the person must read: why a check could not run.
    pub problem: Option<String>,
}

fn trusted_as_flag<S: serde::Serializer>(trusted: &Trusted, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_bool(*trusted == Trusted::Yes)
}

/// The checklist drawn: the sequence and the root, then a line per step and a line under it per
/// note.
pub fn steps_text(checklist: &Checklist) -> Vec<String> {
    let label = &checklist.root_label;
    let width = checklist
        .steps
        .iter()
        .map(|step| step.name.chars().count())
        .max()
        .unwrap_or(0);
    let head = [format!("{}   {label}", checklist.name), String::new()];
    let steps = checklist.steps.iter().flat_map(|step| {
        let after_name = match (step.status, step.line.is_empty()) {
            ("waits", _) => step.notes.first().cloned().unwrap_or_default(),
            ("not started", _) => "not started".to_string(),
            (_, _) => step.line.clone(),
        };
        let line = format!(
            "  {} {}  {:width$}  {after_name}",
            step.mark, step.number, step.name
        );
        let notes = step
            .notes
            .iter()
            .filter(|_| step.status == "partial")
            .map(|note| format!("         {note}"));
        std::iter::once(line.trim_end().to_string()).chain(notes)
    });
    head.into_iter().chain(steps).collect()
}

/// The status of one root: where it stands in every flow (a sequence, as the person sees it),
/// with the holes under each step and what Enter does on it, and every root's progress. The
/// reply of `spellbook.status` and `spellbook status --json`; all its text is built here, so an
/// editor only draws it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RootStatus {
    /// The root shown, as a root input takes it (`Workout`, or `workouts::Workout` when two
    /// features have one); `None` (null) when the project has no root.
    pub root: Option<String>,
    pub feature: Option<String>,
    /// `workouts · Workout`; empty when there is no root.
    pub label: String,
    /// `2 of 4 steps done`, the finished sentence when every step is done, or why there is
    /// nothing to show.
    pub headline: String,
    /// Every step of every flow is done.
    pub done: bool,
    #[serde(serialize_with = "trusted_as_flag")]
    pub trusted: Trusted,
    /// A sentence about the root as a whole: its record does not read, the file asked about
    /// does not read as an aggregate, or a sequence does not load.
    pub problem: Option<String>,
    /// One per sequence file that loads, in file-name order.
    pub flows: Vec<FlowShown>,
    /// Every root: not done and worked on (latest first), not done and never worked on (in the
    /// order `model.toml` finds them), then done.
    pub roots: Vec<RootSummary>,
    /// The generator that makes a new root; left out when no sequence names one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<StartOffered>,
    /// What to do next on the root shown; `None` (null) when no root is shown or it is in no
    /// flow.
    pub next: Option<NextStep>,
}

/// One sequence's steps for the root shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FlowShown {
    /// The sequence's id: what `spellbook.check` takes.
    pub id: String,
    pub name: String,
    /// The input each step's generator takes the root by.
    pub input: String,
    pub steps: Vec<StepWithHoles>,
}

/// A step as the status shows it: the checklist's step without its hole counts, the holes that
/// hold it back listed one by one, and what Enter does on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StepWithHoles {
    pub number: usize,
    pub name: String,
    pub key: String,
    pub generator: Option<String>,
    pub status: &'static str,
    pub mark: &'static str,
    pub line: String,
    pub notes: Vec<String>,
    pub holes: Vec<HoleShown>,
    pub check: Option<CheckShown>,
    pub enter: Enter,
}

impl StepWithHoles {
    /// The step shown (with its notes left without hole counts), its holes and its Enter.
    pub fn of(shown: StepShown, holes: Vec<HoleShown>, enter: Enter) -> StepWithHoles {
        StepWithHoles {
            number: shown.number,
            name: shown.name,
            key: shown.key,
            generator: shown.generator,
            status: shown.status,
            mark: shown.mark,
            line: shown.line,
            notes: shown.notes,
            holes,
            check: shown.check,
            enter,
        }
    }
}

/// An open hole under its step: where its placeholder stands now (the file from the project's
/// root; the line, and the columns in characters, from 1), and the line the status draws for
/// it. The placeholder runs from `column` up to, not including, `end_column`, on its line.
///
/// Example: `{ name: "refuse_log_set", file: "src/…/log_set_workout_test.rs", line: 219,
/// column: 9, end_column: 37, text: "refuse_log_set  log_set_workout_test.rs:219" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HoleShown {
    pub name: String,
    pub kind: String,
    pub file: String,
    pub line: u32,
    pub column: usize,
    pub end_column: usize,
    pub text: String,
}

/// Where a placeholder stands on its line: its line from 1, and its first column and the
/// column just after it, in characters from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaceholderPlace {
    pub line: u32,
    pub column: usize,
    pub end_column: usize,
}

impl HoleShown {
    pub fn at(name: &str, kind: &str, file: &str, place: PlaceholderPlace) -> HoleShown {
        HoleShown {
            name: name.to_string(),
            kind: kind.to_string(),
            file: file.to_string(),
            line: place.line,
            column: place.column,
            end_column: place.end_column,
            text: hole_text(name, file, place.line),
        }
    }
}

/// What Enter on a step does, so the editor decides nothing. Serialised as one of
/// `{"form": {"generator", "given"}}`, `{"file": {"path", "line"}}` or `{"say": "…"}`; the last
/// three variants only ever appear in `next.do`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Enter {
    /// Open the generator's form with the root given: `given = { root = "Workout" }`.
    Form {
        generator: String,
        given: BTreeMap<String, String>,
    },
    /// Open a file (a path from the project's root) at a line from 1: a step done by hand.
    File { path: String, line: u32 },
    /// Only show this sentence: a done step, or one that waits.
    Say(String),
    /// Open a file at a hole: the path from the project's root, the line from 1 and the column
    /// in characters from 1, as the hole is shown. Appears only in `next.do`, never on a status
    /// row, so an older status buffer never meets it.
    Hole {
        path: String,
        line: u32,
        column: usize,
    },
    /// Run the step's check: the sequence's id, the root as a root input takes it, and the
    /// step's number from 1, as `spellbook.check` takes them. Appears only in `next.do`.
    Check {
        sequence: String,
        root: String,
        step: usize,
    },
    /// Show the status of this root (as a root input takes it). Appears only in `next.do`.
    Status { root: String },
}

/// One root in the status's list of roots, to switch to.
///
/// Example: `{ name: "Workout", label: "workouts · Workout", mark: "◐", progress: "2 of 4 ·
/// step 3: check not run", shown: true }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RootSummary {
    /// As a root input takes it, and as `spellbook.status` takes it back.
    pub name: String,
    pub feature: String,
    pub label: String,
    pub mark: &'static str,
    pub progress: String,
    /// Whether this is the root the status shows.
    pub shown: bool,
}

/// How far a root is through its steps, in every flow: the one place that says whether a root
/// is done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootProgress<'a> {
    steps: Vec<&'a StepLine>,
    trusted: Trusted,
}

impl<'a> RootProgress<'a> {
    /// The steps of every flow, in order; `trusted` words a check not run as the editor would.
    pub fn of(steps: Vec<&'a StepLine>, trusted: Trusted) -> RootProgress<'a> {
        RootProgress { steps, trusted }
    }

    /// Whether every step is done (a root with no steps is not).
    pub fn all_done(&self) -> bool {
        !self.steps.is_empty() && self.first_not_done().is_none()
    }

    fn done_count(&self) -> usize {
        self.steps
            .iter()
            .filter(|step| step.status == StepStatus::Done)
            .count()
    }

    /// `✔` when every step is done, else the mark of the first step not done.
    pub fn mark(&self) -> &'static str {
        match self.first_not_done() {
            None => StepStatus::Done.mark(),
            Some(step) => step.status.mark(),
        }
    }

    /// The first step not done, over every flow in order; `None` when every step is done.
    pub fn first_not_done(&self) -> Option<&'a StepLine> {
        self.steps
            .iter()
            .copied()
            .find(|step| step.status != StepStatus::Done)
    }

    /// `2 of 4 · step 3: check not run`, or `done`.
    pub fn progress_text(&self) -> String {
        match self.first_not_done() {
            None => "done".into(),
            Some(step) => {
                let shown = step.shown(self.trusted);
                format!(
                    "{} of {} · step {}: {}",
                    self.done_count(),
                    self.steps.len(),
                    step.number,
                    shown.notes.first().map_or(shown.status, String::as_str)
                )
            }
        }
    }

    /// `2 of 4 steps done`, or, when every step is done, `All 4 steps are done and checked:
    /// nothing left to do for Exercise.`
    pub fn headline_text(&self, root: &str) -> String {
        match self.all_done() {
            true => all_done_text(self.steps.len(), root),
            false => format!("{} of {} steps done", self.done_count(), self.steps.len()),
        }
    }
}

/// The generator that makes a new root, with its name from the pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StartOffered {
    pub generator: String,
    pub label: String,
}

/// The status drawn as lines, as the editor's buffer draws it (without its key line): the root
/// and the headline, the problem when there is one, each flow's steps with their notes and holes under them, then each other
/// root with its progress.
///
/// Example:
///
/// ```text
/// workouts · Workout   2 of 4 steps done
///
///   ✔ 1  Domain model      workout.rs · workout_test.rs
///   ◐ 3  Use cases         find_workout.rs
///          check not run
///          refuse_log_set  log_set_workout_test.rs:219
///
/// ◐ workouts · Routine  0 of 4 · step 1: check not run
/// ```
pub fn status_text(status: &RootStatus) -> Vec<String> {
    let problem = status.problem.iter().map(|problem| problem_text(problem));
    let head = std::iter::once(head_text(status))
        .chain(problem)
        .chain([String::new()]);
    let several_flows = status.flows.len() > 1;
    let steps = status.flows.iter().flat_map(|flow| {
        let name = several_flows.then(|| flow.name.clone());
        name.into_iter().chain(flow_text(flow))
    });
    let others: Vec<String> = status
        .roots
        .iter()
        .filter(|root| !root.shown)
        .map(|root| format!("{} {}  {}", root.mark, root.label, root.progress))
        .collect();
    let gap = (!others.is_empty() && !status.flows.is_empty()).then(String::new);
    head.into_iter()
        .chain(steps)
        .chain(gap)
        .chain(others)
        .collect()
}

/// `workouts · Workout   2 of 4 steps done`, or the headline alone when no root is shown.
fn head_text(status: &RootStatus) -> String {
    match status.label.is_empty() {
        true => status.headline.clone(),
        false => format!("{}   {}", status.label, status.headline),
    }
}

/// `problem: .sorcerer/spellbook/records/workouts.workout.toml: …`.
fn problem_text(problem: &str) -> String {
    format!("problem: {problem}")
}

/// One flow's steps: a line each, then its notes and its holes under it.
fn flow_text(flow: &FlowShown) -> Vec<String> {
    let width = flow
        .steps
        .iter()
        .map(|step| step.name.chars().count())
        .max()
        .unwrap_or(0);
    flow.steps
        .iter()
        .flat_map(|step| {
            let after_name = match step.status {
                "not started" => "not started",
                _ => step.line.as_str(),
            };
            let line = format!(
                "  {} {}  {:width$}  {after_name}",
                step.mark, step.number, step.name
            );
            let under = step
                .notes
                .iter()
                .chain(step.holes.iter().map(|hole| &hole.text))
                .map(|text| format!("         {text}"));
            std::iter::once(line.trim_end().to_string()).chain(under)
        })
        .collect()
}

/// `All 4 steps are done and checked: nothing left to do for Exercise.`
fn all_done_text(steps: usize, root: &str) -> String {
    format!("All {steps} steps are done and checked: nothing left to do for {root}.")
}

/// What Enter on a done step says: `Step 2, Persistence, is done and checked. Edit its files and
/// it opens again.`
pub fn done_step_text(number: usize, name: &str) -> String {
    format!("Step {number}, {name}, is done and checked. Edit its files and it opens again.")
}

/// What Enter on a step that waits says: `Routes and pages waits for step 3.`
pub fn waits_step_text(name: &str, on: usize) -> String {
    format!("{name} waits for step {on}.")
}

/// A hole's line under its step: `refuse_log_set  log_set_workout_test.rs:219`.
fn hole_text(name: &str, file: &str, line: u32) -> String {
    let file_name = file.rsplit('/').next().unwrap_or(file);
    format!("{name}  {file_name}:{line}")
}

// The checklist's text.

/// `waits for step 1`.
fn waits_text(on: usize) -> String {
    format!("waits for step {on}")
}

/// What a note about a step may need to say: whether the editor may run its check, the check's
/// command, and the step's name.
struct NoteTold<'a> {
    trusted: Trusted,
    command: Option<&'a str>,
    step: &'a str,
}

fn not_yet_text(reason: &NotYet, told: &NoteTold) -> String {
    match reason {
        NotYet::Missing(path) => format!("missing {path}"),
        NotYet::HolesOpen { path, count: 1 } => format!("1 hole open in {path}"),
        NotYet::HolesOpen { path, count } => format!("{count} holes open in {path}"),
        NotYet::PickNew(name) => format!("{name} new"),
        NotYet::TablesStale { what_changed } => tables_stale_text(what_changed, told.step),
        NotYet::Check(CheckState::NotRun) if told.trusted == Trusted::No => format!(
            "check not run: trust this project (spellbook trust) to let the editor run {}",
            told.command.unwrap_or_default()
        ),
        NotYet::Check(state) => check_state_text(state),
    }
}

/// What to say of a waiting step whose tables are stale: the files it owns follow the tables
/// approved before, so they may be what keeps the step it waits for from passing. Running it
/// again is the way out, but its plan stops like any other on a file it creates that is
/// already there, and the pack says what to do then; the note does not promise more.
///
/// Example: `the model changed since its tables were approved (Set gained rpe): the files
/// Persistence owns are written for the old model, which may be why step 1 no longer passes;
/// run Persistence again (it stops on a file it creates that is already there: the pack's notes
/// say what to do then)`.
fn waiting_tables_stale_text(what_changed: &str, step: &str, waits_on: usize) -> String {
    format!(
        "the model changed since its tables were approved ({what_changed}): the files {step} \
         owns are written for the old model, which may be why step {waits_on} no longer passes; \
         run {step} again (it stops on a file it creates that is already there: the pack's notes \
         say what to do then)"
    )
}

/// `the model changed since its tables were approved (Set gained rpe): run Persistence again`.
fn tables_stale_text(what_changed: &str, step: &str) -> String {
    format!("the model changed since its tables were approved ({what_changed}): run {step} again")
}

/// `check failed 2026-12-01T01:12:03-05:00`, `check not run`, `files changed since the check:
/// workout.rs (changed on disk)`.
fn check_state_text(state: &CheckState) -> String {
    match state {
        CheckState::Passed { at } => format!("check passed {at}"),
        CheckState::Failed { at } => format!("check failed {at}"),
        CheckState::NotRun => "check not run".into(),
        CheckState::FilesChanged(files) => files_changed_text(files),
        CheckState::NotDeclared => "no check".into(),
    }
}

/// Each changed file named, with where it differs, separated by `; `. When which file changed is
/// not known (an old record), the note says to run the check again.
///
/// Example: `files changed since the check: workout.rs (your open buffer differs from the file
/// on disk); workout_test.rs (changed on disk)`.
fn files_changed_text(files: &[ChangedFile]) -> String {
    if files.iter().all(|file| file.how == HowChanged::Unknown) {
        return "files changed since the check (run the check again to see which)".into();
    }
    let paths: Vec<String> = files.iter().map(|file| file.path.clone()).collect();
    let named: Vec<String> = names_told_apart(&paths)
        .into_iter()
        .zip(files)
        .map(|(name, file)| format!("{name} ({})", how_changed_text(file.how)))
        .collect();
    format!("files changed since the check: {}", named.join("; "))
}

/// What follows a file's name in the note: `changed on disk`, `new since the check`, ….
fn how_changed_text(how: HowChanged) -> &'static str {
    match how {
        HowChanged::OnDisk => "changed on disk",
        HowChanged::OnlyInTheOpenBuffer => "your open buffer differs from the file on disk",
        HowChanged::OnDiskNotReloaded => {
            "changed on disk; your open buffer still has the checked text: reload it"
        }
        HowChanged::NewSinceTheCheck => "new since the check",
        HowChanged::NoLongerCovered => "no longer covered by the check",
        HowChanged::Unknown => "changed",
    }
}

/// How the person is told each file (paths from the root, with `/`), in the same order: its
/// name alone, or its path when another file listed shares the name. The same rule as conjure's
/// list of the files a change touched.
///
/// Example: `src/ports/mod.rs`, `src/ports/walk_in_log/mod.rs` and `src/seat.rs` are told
/// `src/ports/mod.rs`, `src/ports/walk_in_log/mod.rs` and `seat.rs`.
fn names_told_apart(paths: &[String]) -> Vec<String> {
    let name_of = |path: &str| path.rsplit('/').next().unwrap_or(path).to_string();
    paths
        .iter()
        .map(|path| {
            let name = name_of(path);
            let shared = paths.iter().filter(|other| name_of(other) == name).count() > 1;
            if shared { path.clone() } else { name }
        })
        .collect()
}

fn check_shown(state: &CheckState, command: String) -> CheckShown {
    let (word, at) = match state {
        CheckState::Passed { at } => ("passed", Some(at.clone())),
        CheckState::Failed { at } => ("failed", Some(at.clone())),
        CheckState::NotRun | CheckState::NotDeclared => ("not run", None),
        CheckState::FilesChanged(_) => ("files changed", None),
    };
    CheckShown {
        state: word,
        at,
        command,
    }
}

/// The arguments as one line: `make test`; an argument with a space is quoted.
pub fn command_text(args: &[String]) -> String {
    args.iter()
        .map(|arg| match arg.contains(' ') || arg.is_empty() {
            true => format!("\"{arg}\""),
            false => arg.clone(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The files' last names, joined by ` · `: `workout.rs · workout_repo.rs`.
fn files_line(paths: &[String]) -> String {
    paths
        .iter()
        .map(|path| path.rsplit('/').next().unwrap_or(path))
        .collect::<Vec<_>>()
        .join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changed(path: &str, how: HowChanged) -> ChangedFile {
        ChangedFile {
            path: path.into(),
            how,
        }
    }

    #[test]
    fn two_changed_files_that_share_a_name_are_told_by_their_paths() {
        let state = CheckState::FilesChanged(vec![
            changed("a/mod.txt", HowChanged::OnDisk),
            changed("b/mod.txt", HowChanged::OnlyInTheOpenBuffer),
            changed("b/seat.txt", HowChanged::OnDisk),
        ]);
        assert_eq!(
            check_state_text(&state),
            "files changed since the check: a/mod.txt (changed on disk); \
             b/mod.txt (your open buffer differs from the file on disk); seat.txt (changed on disk)"
        );
    }

    #[test]
    fn an_old_record_says_to_check_again() {
        let state = CheckState::FilesChanged(vec![changed("a.txt", HowChanged::Unknown)]);
        assert_eq!(
            check_state_text(&state),
            "files changed since the check (run the check again to see which)"
        );
    }
}
