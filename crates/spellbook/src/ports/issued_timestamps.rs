//! The last `timestamp` spellbook gave a generation it applied, kept so the next one is later.

use sorcerer_core::Result;

use crate::domain::timestamp::Timestamp;

pub trait IssuedTimestamps: Send + Sync {
    /// The last timestamp kept; `None` before the first generation, or when what is kept does
    /// not read.
    fn last(&self) -> Option<Timestamp>;
    /// Keeps this one as the last.
    fn keep(&self, issued: Timestamp) -> Result<()>;
}
