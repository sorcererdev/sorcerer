//! The traits the use cases talk through.

// spellbook:region ports-modules (from crates/lackey/src/ports/*.rs; edit .sorcerer/spellbook/regions.toml, not this block)
pub mod agent;
pub mod clock;
pub mod editor;
pub mod journal;
pub mod permission_store;
pub mod project_context;
pub mod region_store;
pub mod reply_places;
pub mod reply_watch;
pub mod session_changes;
pub mod syntax;
pub mod task_store;
// spellbook:end ports-modules
