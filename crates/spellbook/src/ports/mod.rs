//! The seams a use case talks through.

// spellbook:region ports-modules (from crates/spellbook/src/ports/*.rs; edit .sorcerer/spellbook/regions.toml, not this block)
pub mod anchors;
pub mod check_runner;
pub mod clock;
pub mod generation_store;
pub mod generators;
pub mod grammars;
pub mod holes_store;
pub mod issued_timestamps;
pub mod pack_source;
pub mod records;
pub mod report_store;
pub mod rule_runner;
pub mod sequences;
pub mod shapes;
pub mod workspace;
// spellbook:end ports-modules
