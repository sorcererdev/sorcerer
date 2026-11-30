//! What a tables input holds once resolved: the tables laid out for its root, the changes they
//! were laid out with, and what the aggregate's record said, so the form can say why a record
//! was or was not used.

use crate::domain::aggregate_record::{RecordProblem, record_problem_text};
use crate::domain::table_changes::TableChanges;
use crate::domain::table_layout::TableLayout;

/// The tables of one tables input: the layout, the changes it was made with (those given, over
/// the record's, address by address), and the record's changes left out because no row takes
/// them any more (`dropped`, as `address=value`).
///
/// Example: with `Workout.entries.sets.weight=table` given and the record holding
/// `Workout.entries=workout_entries`, `changes` holds both and the layout has the tables
/// `workouts`, `workout_entries`, `sets` and `weights`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposedTables {
    pub layout: TableLayout,
    pub changes: TableChanges,
    pub dropped: Vec<String>,
}

/// The aggregate's record as the proposal found it, with its path from the project's root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordSeen {
    /// No record yet: the tables are proposed from the rules alone.
    None { path: String },
    /// A record of the model as it is now: its changes seed the proposal.
    Current { path: String },
    /// A record of an earlier shape, ignored; `what_changed` says how the model moved on
    /// (`Set gained rpe`).
    Stale { path: String, what_changed: String },
    /// A record that cannot be read, ignored; the problem names the file and the key.
    Broken { problem: RecordProblem },
}

impl RecordSeen {
    /// The record's path from the project's root.
    pub fn path(&self) -> &str {
        match self {
            RecordSeen::None { path }
            | RecordSeen::Current { path }
            | RecordSeen::Stale { path, .. } => path,
            RecordSeen::Broken { problem } => &problem.file,
        }
    }

    /// The one word the form says of it: `none`, `current`, `stale` or `broken`.
    pub fn age_word(&self) -> &'static str {
        match self {
            RecordSeen::None { .. } => "none",
            RecordSeen::Current { .. } => "current",
            RecordSeen::Stale { .. } => "stale",
            RecordSeen::Broken { .. } => "broken",
        }
    }
}

/// Why a record was not used, as the form shows it; `None` when it was used or there is none.
///
/// Example: a record written before `Set` gained `rpe` gives `record from an earlier shape (Set
/// gained rpe): the tables are proposed afresh`.
pub fn record_not_used_text(seen: &RecordSeen) -> Option<String> {
    match seen {
        RecordSeen::None { .. } | RecordSeen::Current { .. } => None,
        RecordSeen::Stale { what_changed, .. } => Some(format!(
            "record from an earlier shape ({what_changed}): the tables are proposed afresh"
        )),
        RecordSeen::Broken { problem } => Some(format!(
            "{}: the tables are proposed afresh",
            record_problem_text(problem)
        )),
    }
}
