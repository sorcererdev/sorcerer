//! Data and the rules over it, with no I/O.

// spellbook:region domain-modules (from crates/lackey/src/domain/*.rs; edit .sorcerer/spellbook/regions.toml, not this block)
pub mod agent_event;
pub mod answer_prompt;
pub mod budget;
pub mod config;
pub mod continuing;
pub mod cutting;
pub mod edits_text;
pub mod estimate;
pub mod exact_edit;
pub mod file_now;
pub mod final_text;
pub mod jev_window;
pub mod log_text;
pub mod loopback_message;
pub mod mediums;
pub mod partial_stream;
pub mod paths;
pub mod permissions;
pub mod placement;
pub mod plan;
pub mod prompt;
pub mod region;
pub mod region_record;
pub mod rules;
pub mod scry_notes;
pub mod seen_files;
pub mod session_spend;
pub mod status;
pub mod task;
pub mod task_view;
pub mod token_cost;
pub mod tree_readers;
pub mod triage;
pub mod triage_context;
// spellbook:end domain-modules
