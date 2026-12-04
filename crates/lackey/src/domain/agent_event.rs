//! What the agent tells us while it works, read from its stream of JSON lines: the tools it
//! calls (its own and its subagents'), the text it writes, and the end of its turn with what it
//! cost. Only these are read; every other line (the system's, the tools' results) is nothing.

use serde_json::Value;

use crate::domain::plan::{Step, steps_of_todo_write};
use crate::domain::session_spend::CostReported;
use crate::domain::token_cost::{TokenUsage, usage_of};

/// One thing the agent did.
#[derive(Debug, Clone, PartialEq)]
pub enum AgentEvent {
    /// The session started; its id lets a later run resume it.
    Started { session_id: String },
    /// The agent (or a subagent, when `parent` names the call that started it) called a tool.
    ToolUse {
        name: String,
        input: Value,
        parent: Option<String>,
    },
    /// The agent (not a subagent) wrote down its list of steps, or ticked some: the whole list
    /// as it stands now.
    Plan { steps: Vec<Step> },
    /// The agent wrote text (outside any tool).
    Text {
        text: String,
        parent: Option<String>,
    },
    /// One call of the agent (or a subagent) used these tokens; a message the stream repeats
    /// carries the same id.
    Used {
        message_id: String,
        model: String,
        usage: TokenUsage,
    },
    /// The turn ended.
    Finished(Finished),
    /// A resumed session could not be found (Claude Code deletes old sessions; another
    /// machine never had it): nothing ran.
    SessionGone,
}

/// What `claude` writes on its error output when `--resume` names a session it does not have.
/// The wording is from memory of claude's message, not measured. A gone session that says
/// something else is not taken for one: the run then ends as one that never took the answer
/// (the task keeps waiting, nothing is charged, and claude's own words are shown).
const NO_SUCH_SESSION: &str = "No conversation found with session ID";

/// Whether the agent's words (its error output, or a failed result) say the session it was to
/// resume is gone.
///
/// Example: `No conversation found with session ID: 3f2a…` is a gone session.
pub fn says_the_session_is_gone(errors: &str) -> bool {
    errors.contains(NO_SUCH_SESSION)
}

/// The end of a turn, as the agent reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct Finished {
    /// What the agent says it cost: the whole session's total so far, in dollars (an estimate
    /// on a subscription).
    pub cost: Option<CostReported>,
    pub session_id: Option<String>,
    /// Whether the agent says the turn failed (a cap reached, an error).
    pub is_error: bool,
    /// The turn's final text.
    pub text: String,
    pub turns: u32,
}

/// The events one line of the stream holds: a message of the assistant may hold several tool
/// calls and texts; the result holds the end; anything else, or a line that is not JSON, holds
/// none.
///
/// Example: `{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read",
/// "input":{"file_path":"a.txt"}}]},"parent_tool_use_id":null}` is one `ToolUse` of `Read`.
pub fn events_of_line(line: &str) -> Vec<AgentEvent> {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Vec::new();
    };
    match message["type"].as_str() {
        Some("system") if message["subtype"] == "init" => started(&message).into_iter().collect(),
        Some("assistant") => assistant_events(&message),
        Some("result") => vec![end_of_turn(finished(&message))],
        _ => Vec::new(),
    }
}

fn started(message: &Value) -> Option<AgentEvent> {
    let session_id = message["session_id"].as_str()?.to_string();
    Some(AgentEvent::Started { session_id })
}

fn assistant_events(message: &Value) -> Vec<AgentEvent> {
    let parent = message["parent_tool_use_id"].as_str().map(String::from);
    let blocks = message["message"]["content"].as_array();
    let blocks = blocks
        .into_iter()
        .flatten()
        .filter_map(|block| match block["type"].as_str() {
            Some("tool_use") if is_the_agents_own_list(block, &parent) => Some(AgentEvent::Plan {
                steps: steps_of_todo_write(&block["input"]),
            }),
            Some("tool_use") => Some(AgentEvent::ToolUse {
                name: block["name"].as_str().unwrap_or_default().to_string(),
                input: block["input"].clone(),
                parent: parent.clone(),
            }),
            Some("text") => {
                let text = block["text"].as_str().unwrap_or_default().trim();
                (!text.is_empty()).then(|| AgentEvent::Text {
                    text: text.to_string(),
                    parent: parent.clone(),
                })
            }
            _ => None,
        });
    blocks.chain(used(&message["message"])).collect()
}

/// Whether a tool call is the agent's own `TodoWrite`: a subagent's list is its own, not the
/// task's progress.
fn is_the_agents_own_list(block: &Value, parent: &Option<String>) -> bool {
    parent.is_none() && block["name"] == "TodoWrite"
}

/// The tokens a message's call used, when it says.
fn used(message: &Value) -> Option<AgentEvent> {
    Some(AgentEvent::Used {
        message_id: message["id"].as_str()?.to_string(),
        model: message["model"].as_str().unwrap_or_default().to_string(),
        usage: usage_of(&message["usage"])?,
    })
}

/// The end of a turn as an event: a failed one whose words say the session is gone is a gone
/// session, wherever `claude` chose to say so.
fn end_of_turn(finished: Finished) -> AgentEvent {
    if finished.is_error && says_the_session_is_gone(&finished.text) {
        AgentEvent::SessionGone
    } else {
        AgentEvent::Finished(finished)
    }
}

fn finished(message: &Value) -> Finished {
    Finished {
        cost: message["total_cost_usd"]
            .as_f64()
            .map(CostReported::WholeSession),
        session_id: message["session_id"].as_str().map(String::from),
        is_error: message["is_error"].as_bool().unwrap_or(false),
        text: what_the_result_says(message),
        turns: message["num_turns"].as_u64().unwrap_or(0) as u32,
    }
}

/// The result's text: the turn's final text, or, for a failed turn that has none, its errors
/// (each on a line), or else the kind of failure it names (`error_max_turns`), so a failure is
/// never recorded with nothing said.
fn what_the_result_says(message: &Value) -> String {
    let errors = || {
        let lines: Vec<&str> = message["errors"]
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    };
    let failure = || {
        let failed = message["is_error"].as_bool().unwrap_or(false);
        let kind = message["subtype"].as_str().filter(|_| failed)?;
        Some(kind.to_string())
    };
    message["result"]
        .as_str()
        .map(String::from)
        .or_else(errors)
        .or_else(failure)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::domain::plan::PlanProgress;

    #[test]
    fn a_message_holds_its_tool_calls_and_its_text() {
        let line = json!({
            "type": "assistant",
            "parent_tool_use_id": null,
            "message": { "content": [
                { "type": "text", "text": "Looking at the booking.  " },
                { "type": "tool_use", "id": "u1", "name": "Read", "input": { "file_path": "a.txt" } },
            ]},
        })
        .to_string();
        assert_eq!(
            events_of_line(&line),
            [
                AgentEvent::Text {
                    text: "Looking at the booking.".into(),
                    parent: None
                },
                AgentEvent::ToolUse {
                    name: "Read".into(),
                    input: json!({ "file_path": "a.txt" }),
                    parent: None
                },
            ]
        );
    }

    #[test]
    fn a_message_says_the_tokens_its_call_used() {
        let line = json!({
            "type": "assistant",
            "message": { "id": "msg_1", "model": "claude-sonnet-5-5", "content": [],
                         "usage": { "input_tokens": 2, "output_tokens": 141 } },
        })
        .to_string();
        assert_eq!(
            events_of_line(&line),
            [AgentEvent::Used {
                message_id: "msg_1".into(),
                model: "claude-sonnet-5-5".into(),
                usage: TokenUsage {
                    input: 2,
                    output: 141,
                    ..TokenUsage::default()
                },
            }]
        );
    }

    #[test]
    fn a_todo_list_is_a_plan_with_its_done_steps() {
        let line = json!({
            "type": "assistant",
            "parent_tool_use_id": null,
            "message": { "content": [{ "type": "tool_use", "name": "TodoWrite", "input": { "todos": [
                { "content": "rename Order", "status": "completed" },
                { "content": "fix imports", "status": "in_progress" },
            ]}}]},
        })
        .to_string();
        let [AgentEvent::Plan { steps }] = &events_of_line(&line)[..] else {
            panic!("{:?}", events_of_line(&line));
        };
        assert_eq!(PlanProgress::of(steps).done, 1);
        assert_eq!(PlanProgress::of(steps).total, 2);
        // a subagent's list is its own: it is a tool call like any other
        let subagent = line.replace(
            "\"parent_tool_use_id\":null",
            "\"parent_tool_use_id\":\"u7\"",
        );
        assert!(matches!(
            &events_of_line(&subagent)[..],
            [AgentEvent::ToolUse { .. }]
        ));
    }

    #[test]
    fn a_subagent_call_names_its_parent() {
        let line = json!({
            "type": "assistant",
            "parent_tool_use_id": "u7",
            "message": { "content": [{ "type": "tool_use", "name": "Grep", "input": {} }] },
        })
        .to_string();
        let [AgentEvent::ToolUse { parent, .. }] = &events_of_line(&line)[..] else {
            panic!();
        };
        assert_eq!(parent.as_deref(), Some("u7"));
    }

    #[test]
    fn a_failed_result_without_a_final_text_says_its_errors_or_its_kind() {
        let failed = |more: Value| {
            let mut line = json!({ "type": "result", "is_error": true, "session_id": "s1" });
            line.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            events_of_line(&line.to_string())
        };
        let text_of = |events: Vec<AgentEvent>| match &events[..] {
            [AgentEvent::Finished(finished)] => finished.text.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            text_of(failed(json!({ "subtype": "error_max_turns" }))),
            "error_max_turns"
        );
        assert_eq!(
            text_of(failed(
                json!({ "subtype": "error_during_execution", "errors": ["no login", "try again"] })
            )),
            "no login\ntry again"
        );
        assert_eq!(
            failed(json!({ "errors": ["No conversation found with session ID: s1"] })),
            [AgentEvent::SessionGone]
        );
        let said_by_the_agent = json!({
            "type": "result", "is_error": false, "session_id": "s1",
            "result": "claude prints `No conversation found with session ID` for a gone session",
        });
        assert!(matches!(
            &events_of_line(&said_by_the_agent.to_string())[..],
            [AgentEvent::Finished(_)]
        ));
    }

    #[test]
    fn the_result_ends_the_turn_with_its_cost() {
        let line = json!({
            "type": "result", "subtype": "success", "is_error": false, "result": "done",
            "total_cost_usd": 0.71, "num_turns": 9, "session_id": "s1",
        })
        .to_string();
        assert_eq!(
            events_of_line(&line),
            [AgentEvent::Finished(Finished {
                cost: Some(CostReported::WholeSession(0.71)),
                session_id: Some("s1".into()),
                is_error: false,
                text: "done".into(),
                turns: 9,
            })]
        );
    }

    #[test]
    fn the_start_names_the_session_and_other_lines_are_nothing() {
        let init = json!({ "type": "system", "subtype": "init", "session_id": "s1" }).to_string();
        assert_eq!(
            events_of_line(&init),
            [AgentEvent::Started {
                session_id: "s1".into()
            }]
        );
        assert!(events_of_line(r#"{"type":"user","message":{}}"#).is_empty());
        assert!(events_of_line("not json").is_empty());
    }
}
