//! The aggregates' records (`.sorcerer/spellbook/records/`), read as the plan reads the project.

use crate::domain::aggregate_record::{AggregateRecord, RecordProblem};

pub trait Records {
    /// The record of the root in this feature; `None` when there is none.
    fn read(&self, feature: &str, root: &str) -> Result<Option<AggregateRecord>, RecordProblem>;

    /// Every record, by path from the project's root in order, each read or the problem that
    /// stopped it: a broken record is reported, not skipped.
    fn all(&self) -> Vec<(String, Result<AggregateRecord, RecordProblem>)>;
}
