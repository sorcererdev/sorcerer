//! The agent's only way to the person: seven tools, each a medium (a message once, a line in the
//! margin, grey text, a file's new text or one part of it changed in the buffer, a note beside
//! the code, a question), plus the
//! permission tool `claude` asks before a command. Their names, descriptions and argument
//! shapes are what the MCP server lists; [`tool_call_of`] reads a call's arguments.

use serde_json::{Value, json};

/// How the tools are named to the agent: `mcp__lackey__write_file`.
pub const TOOL_PREFIX: &str = "mcp__lackey__";
/// The MCP server's name in the agent's config.
pub const SERVER_NAME: &str = "lackey";
/// The permission tool's name without the prefix.
pub const PERMISSION_TOOL: &str = "permission";

/// One medium tool as the MCP server lists it.
pub struct ToolDefinition {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: fn() -> Value,
}

/// The seven mediums and the permission tool, in the order the server lists them.
pub fn tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "notify",
            description: "Tell the person one short thing, once (a sentence). Use it for news that is about no line: you are done, a run passed.",
            schema: notify_schema,
        },
        ToolDefinition {
            name: "mark",
            description: "Put a line in the margin of a file, with hover text: for a sentence or a paragraph about that line (a finding, a test that fails, why you did not change something). Line counts from 1.",
            schema: mark_schema,
        },
        ToolDefinition {
            name: "ghost",
            description: "Show grey lines under a line of a file, not in the buffer: a line the person may want to type. They go at the person's next edit of that line.",
            schema: ghost_schema,
        },
        ToolDefinition {
            name: "write_file",
            description: "Change a file by giving its whole new text, or make a new file. It lands in the person's editor as one undoable change. Read the whole file with Read first: a write over a file you have not read in full in this run, or that changed since you read or wrote it, is refused (the refusal shows its text now, but that does not count as reading it). To change a part of a file, or a file too long to Read whole, use edit_file.",
            schema: write_file_schema,
        },
        ToolDefinition {
            name: "edit_file",
            description: "Change one part of an existing file: old is its exact current text, which must be in the file exactly once (give enough lines around it to make it so), and new replaces it. It needs no read of the whole file, and lands in the person's editor as one undoable change, as write_file does.",
            schema: edit_file_schema,
        },
        ToolDefinition {
            name: "note",
            description: "Write more than a paragraph (research findings, a plan, a long answer) in markdown. Lackey places it where the person reads it: under the instruction, or in the task's note opened beside the code. Cite code as path:line.",
            schema: note_schema,
        },
        ToolDefinition {
            name: "ask",
            description: "Ask the person a question. Lackey places it where they read it: under the instruction, or in the task's note. They answer in their own words, or pick an option when you give two to four. If no answer comes within two minutes you are told so: finish what does not depend on it and stop; you are resumed with the answer.",
            schema: ask_schema,
        },
        ToolDefinition {
            name: PERMISSION_TOOL,
            description: "Asks the person before a tool runs.",
            schema: permission_schema,
        },
    ]
}

fn notify_schema() -> Value {
    object(&[("text", text_field("the sentence"))], &["text"])
}

fn mark_schema() -> Value {
    object(
        &[
            ("file", text_field("the file, relative to the project root")),
            ("line", number_field("the line, from 1")),
            (
                "text",
                text_field("what to say; the first line shows in the margin, the rest on hover"),
            ),
            (
                "severity",
                json!({ "type": "string", "enum": ["information", "warning", "hint"] }),
            ),
        ],
        &["file", "line", "text"],
    )
}

fn ghost_schema() -> Value {
    object(
        &[
            ("file", text_field("the file, relative to the project root")),
            ("line", number_field("the line, from 1")),
            (
                "lines",
                json!({ "type": "array", "items": { "type": "string" } }),
            ),
        ],
        &["file", "line", "lines"],
    )
}

fn write_file_schema() -> Value {
    object(
        &[
            ("path", text_field("the file, relative to the project root")),
            ("text", text_field("the whole new text of the file")),
        ],
        &["path", "text"],
    )
}

fn edit_file_schema() -> Value {
    object(
        &[
            ("path", text_field("the file, relative to the project root")),
            (
                "old",
                text_field("the exact text to replace, found in the file exactly once"),
            ),
            ("new", text_field("the text that replaces it")),
        ],
        &["path", "old", "new"],
    )
}

fn note_schema() -> Value {
    object(
        &[
            ("title", text_field("a few words")),
            ("text", text_field("the note, in markdown")),
        ],
        &["title", "text"],
    )
}

fn ask_schema() -> Value {
    object(
        &[
            ("question", text_field("the question, as long as it needs")),
            (
                "options",
                json!({ "type": "array", "items": { "type": "string" }, "minItems": 2, "maxItems": 4, "description": "answers to pick from, when there are some: two to four" }),
            ),
            (
                "default",
                text_field("the option you would take, when you would take one"),
            ),
        ],
        &["question"],
    )
}

fn permission_schema() -> Value {
    object(
        &[
            ("tool_name", text_field("the tool")),
            ("input", json!({ "type": "object" })),
            ("tool_use_id", text_field("the call")),
        ],
        &["tool_name", "input"],
    )
}

fn object(properties: &[(&str, Value)], required: &[&str]) -> Value {
    let properties: serde_json::Map<String, Value> = properties
        .iter()
        .map(|(name, schema)| (name.to_string(), schema.clone()))
        .collect();
    json!({ "type": "object", "properties": properties, "required": required })
}

fn text_field(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

fn number_field(description: &str) -> Value {
    json!({ "type": "integer", "description": description })
}

/// How a line in the margin looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkSeverity {
    Information,
    Warning,
    Hint,
}

/// A question the agent asks the person: any length, answered in their own words or by one of
/// its options (none, or two to four).
#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    pub question: String,
    pub options: Vec<String>,
    /// The option the agent would take, when it named one.
    pub default: Option<String>,
}

/// A medium tool call with its arguments read.
#[derive(Debug, Clone, PartialEq)]
pub enum ToolCall {
    Notify {
        text: String,
    },
    Mark {
        file: String,
        line: u32,
        text: String,
        severity: MarkSeverity,
    },
    Ghost {
        file: String,
        line: u32,
        lines: Vec<String>,
    },
    WriteFile {
        path: String,
        text: String,
    },
    /// `old`, found once in the file, replaced by `new`.
    EditFile {
        path: String,
        old: String,
        new: String,
    },
    Note {
        title: String,
        text: String,
    },
    Ask(Ask),
}

/// The call of the tool named `name` (without the prefix), its arguments read; the sentence
/// to give back to the agent when a needed argument is missing or the tool is unknown.
///
/// Example: `tool_call_of("notify", {"text": "done"})` is `Notify { text: "done" }`;
/// `tool_call_of("notify", {})` is `Err("notify needs text")`.
pub fn tool_call_of(name: &str, arguments: &Value) -> Result<ToolCall, String> {
    let text = |key: &str| {
        arguments[key]
            .as_str()
            .map(String::from)
            .ok_or_else(|| format!("{name} needs {key}"))
    };
    let line = || {
        arguments["line"]
            .as_u64()
            .filter(|line| *line >= 1)
            .map(|line| line as u32)
            .ok_or_else(|| format!("{name} needs line, a number from 1"))
    };
    match name {
        "notify" => Ok(ToolCall::Notify {
            text: text("text")?,
        }),
        "mark" => Ok(ToolCall::Mark {
            file: text("file")?,
            line: line()?,
            text: text("text")?,
            severity: severity_of(&arguments["severity"]),
        }),
        "ghost" => Ok(ToolCall::Ghost {
            file: text("file")?,
            line: line()?,
            lines: strings_of(&arguments["lines"]),
        }),
        "write_file" => Ok(ToolCall::WriteFile {
            path: text("path")?,
            text: text("text")?,
        }),
        "edit_file" => Ok(ToolCall::EditFile {
            path: text("path")?,
            old: text("old")?,
            new: text("new")?,
        }),
        "note" => Ok(ToolCall::Note {
            title: text("title")?,
            text: text("text")?,
        }),
        "ask" => ask_of(arguments, text("question")?),
        other => Err(format!("there is no tool {other}")),
    }
}

/// An `ask`: its question, and its options when it gives two to four.
fn ask_of(arguments: &Value, question: String) -> Result<ToolCall, String> {
    let options = strings_of(&arguments["options"]);
    if options.len() == 1 || options.len() > 4 {
        return Err("ask takes no options, or two to four".to_string());
    }
    Ok(ToolCall::Ask(Ask {
        question,
        options,
        default: arguments["default"].as_str().map(String::from),
    }))
}

fn severity_of(value: &Value) -> MarkSeverity {
    match value.as_str() {
        Some("warning") => MarkSeverity::Warning,
        Some("hint") => MarkSeverity::Hint,
        _ => MarkSeverity::Information,
    }
}

fn strings_of(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(String::from)
        .collect()
}

/// Whether a tool call (by its full name) speaks to the person through a medium.
pub fn is_a_medium(full_name: &str) -> bool {
    full_name
        .strip_prefix(TOOL_PREFIX)
        .is_some_and(|name| name != PERMISSION_TOOL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_a_schema_that_is_an_object() {
        let tools = tool_definitions();
        assert_eq!(tools.len(), 8);
        for tool in tools {
            assert_eq!((tool.schema)()["type"], "object", "{}", tool.name);
        }
    }

    #[test]
    fn a_call_reads_its_arguments_and_names_what_is_missing() {
        assert_eq!(
            tool_call_of("mark", &json!({ "file": "a.txt", "line": 3, "text": "x" })),
            Ok(ToolCall::Mark {
                file: "a.txt".into(),
                line: 3,
                text: "x".into(),
                severity: MarkSeverity::Information
            })
        );
        assert_eq!(
            tool_call_of("mark", &json!({ "file": "a.txt", "line": 0, "text": "x" })),
            Err("mark needs line, a number from 1".into())
        );
        assert_eq!(
            tool_call_of("write_file", &json!({ "path": "a" })),
            Err("write_file needs text".into())
        );
        assert_eq!(
            tool_call_of("shout", &json!({})),
            Err("there is no tool shout".into())
        );
    }

    #[test]
    fn an_ask_takes_no_options_or_two_to_four_and_a_default() {
        let ask = |arguments: Value| tool_call_of("ask", &arguments);
        assert_eq!(
            ask(json!({ "question": "Which tables does it touch, and why?" })),
            Ok(ToolCall::Ask(Ask {
                question: "Which tables does it touch, and why?".into(),
                options: Vec::new(),
                default: None,
            }))
        );
        assert_eq!(
            ask(json!({ "question": "q", "options": ["a"] })),
            Err("ask takes no options, or two to four".into())
        );
        assert!(ask(json!({ "question": "q", "options": ["a", "b", "c", "d", "e"] })).is_err());
        assert_eq!(
            ask(
                json!({ "question": "Rename the table?", "options": ["rename it", "keep it"], "default": "keep it" })
            ),
            Ok(ToolCall::Ask(Ask {
                question: "Rename the table?".into(),
                options: vec!["rename it".into(), "keep it".into()],
                default: Some("keep it".into()),
            }))
        );
    }

    #[test]
    fn the_ask_schema_has_no_place_and_no_way_to_ask() {
        let schema = ask_schema();
        let properties = schema["properties"].as_object().unwrap();
        let mut names: Vec<&str> = properties.keys().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(names, ["default", "options", "question"]);
        assert_eq!(schema["required"], json!(["question"]));
    }

    #[test]
    fn the_permission_tool_is_no_medium() {
        assert!(is_a_medium("mcp__lackey__notify"));
        assert!(!is_a_medium("mcp__lackey__permission"));
        assert!(!is_a_medium("Read"));
    }
}
