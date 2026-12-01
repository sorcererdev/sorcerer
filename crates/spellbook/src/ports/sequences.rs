//! Where the project's sequences come from.

use crate::domain::sequence::{Sequence, SequenceProblem};

/// The project's sequences, each loaded or the problem that stopped it.
pub trait Sequences: Send + Sync {
    /// Every sequence, by id; one broken sequence does not hide the others.
    fn all(&self) -> Vec<Result<Sequence, SequenceProblem>>;
    /// The sequence with this id; `None` when the project has none by that id.
    fn named(&self, id: &str) -> Option<Result<Sequence, SequenceProblem>>;
}
