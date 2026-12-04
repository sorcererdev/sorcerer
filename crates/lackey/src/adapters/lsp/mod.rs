//! lackey's language server: regions cut from the person's edits and triaged on idle,
//! answered and checked on save, offered as tasks; tasks that speak through the editor; their
//! marks and what the person does with them.
//!
//! - `lackey_server.rs`: `serve` and the product the host serves; `server_config.rs` and
//!   `server_state.rs`: what it is built from and what its threads share.
//! - `watch.rs`: the last looks, the idle clock, the save.
//! - `regions.rs`: triage, answers, and a region's actions.
//! - `placed.rs`: where a reply is placed (an answer on save, a task's note or last words), the
//!   overrule actions, a task's reply waiting on its instruction's line.
//! - `tasks.rs`: a task from the editor, its end, its marks and their actions.
//! - `keep_task.rs`: *Keep this task*, which asks the editor to save a task's files.
//! - `editor_port.rs`: `LspEditor`, the `Editor` port over the protocol (`write_file` as
//!   `workspace/applyEdit`, `ghost`, `note`, `progress`, the person's edits since a look).
//! - `asks.rs`: the agent's questions waiting on a line or in the picker.
//! - `continuing.rs`: what triage is told of the tasks (to continue a finished one, to take text
//!   written elsewhere for an open question's answer) and *send this as your answer*.
//! - `working.rs`: what is being worked on (a task, a question, a claim), drawn on its line.
//! - `publisher.rs`: a file's marks; `commands.rs`: the capabilities, code actions, commands.

// spellbook:region lsp-modules (from crates/lackey/src/adapters/lsp/*.rs; edit .sorcerer/spellbook/regions.toml, not this block)
mod asks;
mod commands;
mod continuing;
mod editor_port;
mod keep_task;
mod lackey_server;
mod placed;
mod publisher;
mod regions;
mod server_config;
mod server_state;
mod task_state;
mod tasks;
mod watch;
mod working;
// spellbook:end lsp-modules

pub use lackey_server::serve;
pub use server_config::{
    IDLE, OpenProject, ServerConfig, TASK_VIEW_EVERY, WireDecider, WireResearcher,
};
