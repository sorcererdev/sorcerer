//! A helper process's request, answered for the live task it names.

use std::path::Path;

use sorcerer_core::domain::paths::forward_slashes;

use crate::domain::loopback_message::{LoopbackReply, RequestBody};
use crate::domain::mediums::{PERMISSION_TOOL, TOOL_PREFIX};
use crate::domain::paths::project_relative;
use crate::domain::seen_files::{FileRead, ReadCovers};

use super::feed::edits_for_agent;
use super::permissions::answer_permission;
use super::showing::heard_from_the_agent;
use super::task_deps::{LiveTask, TaskDeps};
use super::tool_calls::answer_tool_call;

/// Answers a request from one of the task's helper processes: the person's edits (a hook, which
/// also reports a `Read` the agent just made), a medium's call or a permission question (the
/// MCP server). A task that is over answers nothing more.
pub fn answer_request(live: &LiveTask, body: &RequestBody, deps: &TaskDeps) -> LoopbackReply {
    if !live.is_live() {
        return LoopbackReply::error("the task is over");
    }
    heard_from_the_agent(live, deps);
    match body {
        RequestBody::Edits { event, read } => {
            if let Some(read) = read {
                saw_read(live, read, deps);
            }
            edits_for_agent(live, event, deps)
        }
        RequestBody::Tool { name, arguments } => {
            let name = name.strip_prefix(TOOL_PREFIX).unwrap_or(name);
            if name == PERMISSION_TOOL {
                let tool = arguments["tool_name"].as_str().unwrap_or_default();
                return answer_permission(live, tool, &arguments["input"], deps);
            }
            answer_tool_call(live, name, arguments, deps)
        }
        RequestBody::Permission { tool, input } => answer_permission(live, tool, input, deps),
    }
}

/// A `Read` the hook reported: one of the main agent's that showed every line makes the text it
/// showed seen whole, so a `write_file` over the file lands while the file still holds that
/// text. A read of a part counts for nothing (and a subagent's never reaches here:
/// `FileRead::of_hook_input`). The text is the read's, not the editor's: a `Read` shows the
/// disk, and a buffer with the person's unsaved edits is not what the agent saw.
///
/// Example: `Read` of `/project/src/workout.txt` from line 112, 16 lines of 161, leaves the file
/// unseen; the same `Read` with no offset, 161 of 161, makes it seen.
fn saw_read(live: &LiveTask, read: &FileRead, deps: &TaskDeps) {
    if read.covers() == ReadCovers::Part {
        return;
    }
    // claude names the file by its full path; a link in the root's own path can make that
    // differ from the root, so the path is resolved before giving up on it
    let relative = project_relative(&deps.root, &read.path)
        .or_else(|| deps.fences.relative(Path::new(&read.path)));
    if let Some(relative) = relative {
        live.read_whole(&forward_slashes(&relative), &read.text);
    }
}
