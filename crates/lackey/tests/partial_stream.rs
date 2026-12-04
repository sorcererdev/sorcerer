//! The partial-stream reader on a long input: each fragment is read once, so a call's input of
//! megabytes costs no more per fragment than a short one. Out here because the domain's own
//! tests may not read the clock.

use std::time::{Duration, Instant};

use lackey::domain::agent_event::AgentEvent;
use lackey::domain::partial_stream::PartialStreamReader;
use serde_json::{Value, json};

fn stream_event(event: Value) -> String {
    json!({ "type": "stream_event", "parent_tool_use_id": null, "event": event }).to_string()
}

fn fragment(partial_json: &str) -> String {
    stream_event(json!({ "type": "content_block_delta", "index": 1,
        "delta": { "type": "input_json_delta", "partial_json": partial_json } }))
}

#[test]
fn a_long_input_is_read_once_and_a_late_path_is_still_found() {
    // four megabytes of a subagent's prompt in forty thousand fragments, then the keys: read
    // again at every fragment this takes minutes; read once, under a second
    let start = stream_event(json!({ "type": "content_block_start", "index": 1,
        "content_block": { "type": "tool_use", "name": "Agent", "input": {} } }));
    let piece = "x".repeat(100);
    let lines: Vec<String> = [start, fragment("{\"prompt\": \"")]
        .into_iter()
        .chain((0..40_000).map(|_| fragment(&piece)))
        .chain([fragment("\", \"path\": \"late.txt\", \"text\": \"a\\n")])
        .collect();
    let mut reader = PartialStreamReader::default();
    let began = Instant::now();
    let events: Vec<AgentEvent> = lines
        .iter()
        .flat_map(|line| reader.events_of(line, Duration::from_secs(1)))
        .collect();
    assert!(
        began.elapsed() < Duration::from_secs(10),
        "{:?}",
        began.elapsed()
    );
    assert_eq!(
        events,
        [AgentEvent::Composing {
            tool: "Agent".into(),
            path: "late.txt".into(),
            lines: 1,
        }]
    );
}
