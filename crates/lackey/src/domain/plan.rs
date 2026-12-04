//! The agent's own list of steps (its `TodoWrite`), and how far along it is.

use serde::Serialize;
use serde_json::Value;

/// Where one step of the agent's list stands; sent to the editor as `waiting`, `doing` or
/// `done`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StepState {
    Waiting,
    Doing,
    Done,
}

/// One step of the agent's list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Step {
    pub text: String,
    pub state: StepState,
}

/// How far along a list is: `5 of 16`, and the step being done now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanProgress {
    pub done: usize,
    pub total: usize,
    pub current: Option<String>,
}

impl PlanProgress {
    /// The steps done out of all of them, and the first step being done.
    ///
    /// Example: steps `a` done, `b` doing, `c` waiting are `1 of 3`, current `b`.
    pub fn of(steps: &[Step]) -> PlanProgress {
        PlanProgress {
            done: steps
                .iter()
                .filter(|step| step.state == StepState::Done)
                .count(),
            total: steps.len(),
            current: steps
                .iter()
                .find(|step| step.state == StepState::Doing)
                .map(|step| step.text.clone()),
        }
    }
}

/// The steps a `TodoWrite` call holds, in order: each todo's text and whether it is pending, in
/// progress or completed. A todo with no text is left out, and a status this does not know
/// counts as waiting.
///
/// Example: `{"todos":[{"content":"rename Order","status":"completed"}]}` is one done step.
pub fn steps_of_todo_write(input: &Value) -> Vec<Step> {
    input["todos"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|todo| {
            let text = todo["content"].as_str()?.trim();
            (!text.is_empty()).then(|| Step {
                text: text.to_string(),
                state: match todo["status"].as_str() {
                    Some("completed") => StepState::Done,
                    Some("in_progress") => StepState::Doing,
                    _ => StepState::Waiting,
                },
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn step(text: &str, state: StepState) -> Step {
        Step {
            text: text.into(),
            state,
        }
    }

    #[test]
    fn the_steps_done_are_counted_out_of_all_and_the_one_in_progress_is_current() {
        let steps = [
            step("a", StepState::Done),
            step("b", StepState::Doing),
            step("c", StepState::Waiting),
        ];
        assert_eq!(
            PlanProgress::of(&steps),
            PlanProgress {
                done: 1,
                total: 3,
                current: Some("b".into())
            }
        );
        assert_eq!(PlanProgress::of(&[]).total, 0);
    }

    #[test]
    fn a_todo_write_input_is_read_into_steps() {
        let input = json!({ "todos": [
            { "content": "rename Order", "status": "completed", "activeForm": "renaming" },
            { "content": "fix imports", "status": "in_progress" },
            { "content": "run the tests", "status": "pending" },
            { "content": "  ", "status": "pending" },
            { "status": "pending" },
        ]});
        assert_eq!(
            steps_of_todo_write(&input),
            [
                step("rename Order", StepState::Done),
                step("fix imports", StepState::Doing),
                step("run the tests", StepState::Waiting),
            ]
        );
        assert!(steps_of_todo_write(&json!({})).is_empty());
    }
}
