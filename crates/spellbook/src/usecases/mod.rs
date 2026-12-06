//! The API: each use case is one thing spellbook does, given its ports.

// spellbook:region usecases-modules (from crates/spellbook/src/usecases/*.rs; edit .sorcerer/spellbook/regions.toml, not this block)
pub mod apply_plan;
pub mod check_files;
pub mod check_project;
pub mod check_since;
pub mod check_texts;
pub mod choices_for;
pub mod describe_form;
pub mod edit_form;
pub mod find_aggregates;
pub mod fixes_for;
pub mod install_pack;
pub mod list_generators;
pub mod open_holes;
pub mod owned_writing;
pub mod pick_offer;
pub mod plan_fix;
pub mod plan_generation;
pub mod planned_view;
pub mod propose_tables;
pub mod record_step;
pub mod root_status;
pub mod run_check;
pub mod sequence_places;
pub mod sequence_status;
pub mod sync_owned;
pub mod sync_regions;
pub mod tables_form;
pub mod update_pack;
// spellbook:end usecases-modules
