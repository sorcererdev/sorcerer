//! The status line of a running task, derived from what the agent does, never written by it:
//! `lackey: refuse late cancellations · reading booking.txt · $0.12`.

use std::path::Path;

use serde_json::Value;

use crate::domain::log_text::{files_text, seconds_text, usd};
use crate::domain::mediums::TOOL_PREFIX;
use crate::domain::plan::{PlanProgress, Step};
use crate::domain::token_cost::Pricing;

/// What a tool call is doing, in a few words: `reading booking.txt`, `searching Slot`, `running
/// pytest`, `writing cancel_booking.txt`, `asking you`. A subagent's call is said as
/// `subagent: reading …`. Paths are named by their file name; `root` is cut from absolute ones.
///
/// A command the stream shows has not been allowed yet: every command goes through the
/// permission tool first, which says `running …` once it is allowed.
///
/// Example: `Bash` with `{"command": "uv run pytest -q"}` is `waiting until allowed: uv`.
pub fn activity_of(name: &str, input: &Value, parent: Option<&str>, root: &Path) -> String {
    let doing = doing_of(name, input, root);
    match parent {
        Some(_) => format!("subagent: {doing}"),
        None => doing,
    }
}

fn doing_of(name: &str, input: &Value, root: &Path) -> String {
    let field = |key: &str| input[key].as_str().unwrap_or_default().to_string();
    let file = |key: &str| file_name_of(&field(key), root);
    match name.strip_prefix(TOOL_PREFIX) {
        Some("write_file") => format!("writing {}", file("path")),
        Some("ask") | Some("permission") => "asking you".to_string(),
        Some("note") => "writing a note".to_string(),
        Some(_) => "telling you".to_string(),
        None => match name {
            "Write" | "Edit" => format!("writing {}", file("file_path")),
            "Read" => format!("reading {}", file("file_path")),
            "Grep" | "Glob" => format!("searching {}", field("pattern")),
            "Bash" => format!("waiting until allowed: {}", programs_of(&field("command"))),
            "Agent" | "Task" => "starting a subagent".to_string(),
            "WebSearch" => "searching the web".to_string(),
            "WebFetch" => "reading the web".to_string(),
            // Claude Code loading its own tools' definitions: nothing the person asked about
            "ToolSearch" => "getting ready".to_string(),
            other => format!("using {other}"),
        },
    }
}

/// Where a command stands with the person: asked and not answered yet, allowed, or denied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandVerdict {
    Waiting,
    Allowed,
    Denied,
}

/// What a command is doing once the person was asked about it, by its programs:
/// `waiting for you: ls`, `running ls`, `denied: ls`.
///
/// Example: `command_activity("ls -a && cat CLAUDE.md", CommandVerdict::Denied)` is `denied: ls,
/// cat`.
pub fn command_activity(command: &str, verdict: CommandVerdict) -> String {
    let programs = programs_of(command);
    match verdict {
        CommandVerdict::Waiting => format!("waiting for you: {programs}"),
        CommandVerdict::Allowed => format!("running {programs}"),
        CommandVerdict::Denied => format!("denied: {programs}"),
    }
}

/// at most this many programs of a chain are named; the rest is `…`
const PROGRAMS_NAMED: usize = 3;

/// The programs a command runs, in order and each once: the first word of each part of a chain
/// (split at `;`, `&&`, `||`, `|`, `&` and new lines), past any `NAME=value`, without brackets.
/// At most 3 are named.
///
/// Example: `ls; cat pyproject.toml && FOO=1 uv run pytest | tail` is `ls, cat, uv, …`, and
/// `ls -a` is `ls`.
fn programs_of(command: &str) -> String {
    let mut programs: Vec<&str> = Vec::new();
    for part in command.split([';', '&', '|', '\n']) {
        let program = part
            .split_whitespace()
            .map(|word| word.trim_matches(['(', '{', ')', '}']))
            .find(|word| !word.is_empty() && !is_assignment(word));
        if let Some(program) = program
            && !programs.contains(&program)
        {
            programs.push(program);
        }
    }
    match programs.len() {
        0 => "a command".to_string(),
        n if n <= PROGRAMS_NAMED => programs.join(", "),
        _ => format!("{}, \u{2026}", programs[..PROGRAMS_NAMED].join(", ")),
    }
}

/// `NAME=value` before a program: an environment variable set for it, not the program.
fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// A path as the status line names it: its last part.
fn file_name_of(path: &str, root: &Path) -> String {
    let relative = Path::new(path)
        .strip_prefix(root)
        .unwrap_or(Path::new(path));
    relative
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

/// What a running task says about itself, in parts. Each part is shown only when it is known:
/// steps, files, activity (with its detail), spend, clock.
///
/// Example: `TaskProgress::of("rename Order", "writing invoice.txt")` with 5 of 16 steps done, $0.61
/// spent and 4m12s gone has `status_text` `rename Order · 5 of 16 · writing invoice.txt · $0.61 ·
/// 4m12s` and `home_text` `5 of 16 · writing invoice.txt · $0.61 · 4m12s`.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskProgress {
    pub title: String,
    /// What it does now: `reading booking.txt`.
    pub activity: String,
    /// The agent's step list as it stands; empty when it keeps none.
    pub steps: Vec<Step>,
    /// How many files the task has written so far.
    pub files_written: usize,
    /// A fact about the activity in brackets after it: `212 lines`.
    pub detail: Option<String>,
    /// What the whole task has spent, in dollars.
    pub spent_usd: f64,
    /// Whether the spend was counted at the models' own prices, or high for a model with none.
    pub pricing: Pricing,
    /// What the task may spend, in dollars; shown beside the spend from three quarters of it.
    pub cap_usd: f64,
    /// Seconds since this run of the task started.
    pub elapsed_seconds: u64,
    /// The seconds of the task's earlier runs, for a task resumed after a pause; 0 for a task
    /// in its first run.
    pub earlier_seconds: u64,
    pub standing: Standing,
}

/// Whether the task is getting on with it, or what it is waiting for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Working,
    /// The agent asked a question and waits for the answer.
    WaitingForAnswer,
    /// A command waits for the person's yes; the activity names it.
    WaitingForPermission,
    /// Nothing at all has come from the agent for this many seconds.
    Quiet {
        seconds: u64,
    },
}

impl TaskProgress {
    /// A task that has just started: no steps, no files, nothing spent.
    pub fn of(title: &str, activity: &str) -> TaskProgress {
        TaskProgress {
            title: title.to_string(),
            activity: activity.to_string(),
            steps: Vec::new(),
            files_written: 0,
            detail: None,
            spent_usd: 0.0,
            pricing: Pricing::Known,
            cap_usd: 0.0,
            elapsed_seconds: 0,
            earlier_seconds: 0,
            standing: Standing::Working,
        }
    }
}

/// Spend is shown against the cap from this part of it.
const CAP_SHOWN_FROM: f64 = 0.75;

/// The status line: the task's title, then the parts that are known, in this order: steps (or
/// the files written, when the agent keeps no list), what it does now with its detail, the
/// spend, the clock (the task's earlier runs and this one).
///
/// Example: `rename Order · 5 of 16 · writing invoice.txt (212 lines) · $1.52 of $2.00 · 4m12s`;
/// with no step list, `rename Order · 7 files · reading a.txt · $0.12 · 9s`. A spend counted on a
/// model with no known price says so: `$0.12 (price unknown, counted high)`.
pub fn status_text(progress: &TaskProgress) -> String {
    let mut parts = vec![progress.title.clone()];
    parts.extend(parts_of(progress));
    parts.join(" \u{b7} ")
}

/// The same without the title: what the end of the task's own line says, since the line
/// already shows what was asked.
///
/// Example: `5 of 16 · writing invoice.txt (212 lines) · $0.61 · 4m12s`.
pub fn home_text(progress: &TaskProgress) -> String {
    parts_of(progress).join(" \u{b7} ")
}

/// The same without the title or the clock: what an editor that ticks the clock itself shows
/// (`sorcerer/task`), so its clock moves between two messages.
///
/// Example: `5 of 16 · writing invoice.txt (212 lines) · $0.61`.
pub fn progress_text(progress: &TaskProgress) -> String {
    parts_without_the_clock(progress).join(" \u{b7} ")
}

fn parts_of(progress: &TaskProgress) -> Vec<String> {
    let mut parts = parts_without_the_clock(progress);
    parts.push(seconds_text(
        (progress.earlier_seconds + progress.elapsed_seconds) as f64,
    ));
    parts
}

fn parts_without_the_clock(progress: &TaskProgress) -> Vec<String> {
    [
        steps_part(progress),
        Some(activity_part(progress)),
        Some(spend_part(progress)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn steps_part(progress: &TaskProgress) -> Option<String> {
    match PlanProgress::of(&progress.steps) {
        plan if plan.total > 0 => Some(format!("{} of {}", plan.done, plan.total)),
        _ if progress.files_written > 0 => Some(files_text(progress.files_written)),
        _ => None,
    }
}

fn activity_part(progress: &TaskProgress) -> String {
    match progress.standing {
        Standing::Quiet { seconds } => format!("no news for {seconds}s"),
        Standing::WaitingForAnswer => "waiting for your answer".to_string(),
        Standing::Working | Standing::WaitingForPermission => match &progress.detail {
            Some(detail) => format!("{} ({detail})", progress.activity),
            None => progress.activity.clone(),
        },
    }
}

fn spend_part(progress: &TaskProgress) -> String {
    let near_the_cap =
        progress.cap_usd > 0.0 && progress.spent_usd >= progress.cap_usd * CAP_SHOWN_FROM;
    let spend = if near_the_cap {
        format!("{} of {}", usd(progress.spent_usd), usd(progress.cap_usd))
    } else {
        usd(progress.spent_usd)
    };
    match progress.pricing {
        Pricing::Known => spend,
        Pricing::UnknownCountedHigh => format!("{spend} ({})", counted_high_text()),
    }
}

/// What a spend counted at the dearest known price says after it.
fn counted_high_text() -> &'static str {
    "price unknown, counted high"
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::domain::plan::StepState;

    #[test]
    fn each_tool_says_what_it_does() {
        let root = Path::new("/p");
        let cases = [
            (
                "Read",
                json!({ "file_path": "/p/src/booking.txt" }),
                "reading booking.txt",
            ),
            ("Grep", json!({ "pattern": "Slot" }), "searching Slot"),
            (
                "Bash",
                json!({ "command": "make test" }),
                "waiting until allowed: make",
            ),
            (
                "mcp__lackey__write_file",
                json!({ "path": "src/a.txt" }),
                "writing a.txt",
            ),
            ("mcp__lackey__ask", json!({}), "asking you"),
            ("Agent", json!({}), "starting a subagent"),
            ("TodoWrite", json!({}), "using TodoWrite"),
            (
                "ToolSearch",
                json!({ "query": "select:x" }),
                "getting ready",
            ),
        ];
        for (name, input, said) in cases {
            assert_eq!(activity_of(name, &input, None, root), said, "{name}");
        }
        assert_eq!(
            activity_of(
                "Read",
                &json!({ "file_path": "docs/routes.md" }),
                Some("u1"),
                root
            ),
            "subagent: reading routes.md"
        );
    }

    #[test]
    fn a_command_asked_about_says_where_it_stands() {
        let command = "ls -a && cat CLAUDE.md";
        assert_eq!(
            command_activity(command, CommandVerdict::Waiting),
            "waiting for you: ls, cat"
        );
        assert_eq!(
            command_activity(command, CommandVerdict::Allowed),
            "running ls, cat"
        );
        assert_eq!(
            command_activity(command, CommandVerdict::Denied),
            "denied: ls, cat"
        );
    }

    #[test]
    fn a_chain_is_said_as_its_programs_without_its_separators() {
        let said = |command| command_activity(command, CommandVerdict::Denied);
        assert_eq!(said("ls; cat pyproject.toml"), "denied: ls, cat");
        assert_eq!(said("ls -a"), "denied: ls");
        assert_eq!(said("cat a | grep b | grep c"), "denied: cat, grep");
        assert_eq!(
            said("FOO=1 make test || (cd src && ls)"),
            "denied: make, cd, ls"
        );
        assert_eq!(said("a; b; c; d"), "denied: a, b, c, \u{2026}");
        assert_eq!(said(" ; "), "denied: a command");
    }

    fn progress_at_five_of_sixteen() -> TaskProgress {
        let step = |i: usize| Step {
            text: format!("m{i}.txt"),
            state: match i {
                i if i < 5 => StepState::Done,
                5 => StepState::Doing,
                _ => StepState::Waiting,
            },
        };
        TaskProgress {
            steps: (0..16).map(step).collect(),
            files_written: 7,
            detail: Some("212 lines".into()),
            spent_usd: 0.61,
            cap_usd: 2.0,
            elapsed_seconds: 252,
            ..TaskProgress::of("rename Order to Purchase", "writing invoice.txt")
        }
    }

    #[test]
    fn the_status_names_steps_file_detail_spend_in_that_order() {
        let progress = progress_at_five_of_sixteen();
        assert_eq!(
            status_text(&progress),
            "rename Order to Purchase \u{b7} 5 of 16 \u{b7} writing invoice.txt (212 lines) \u{b7} $0.61 \u{b7} 4m12s"
        );
        assert_eq!(
            home_text(&progress),
            "5 of 16 \u{b7} writing invoice.txt (212 lines) \u{b7} $0.61 \u{b7} 4m12s"
        );
        assert_eq!(
            progress_text(&progress),
            "5 of 16 \u{b7} writing invoice.txt (212 lines) \u{b7} $0.61"
        );
    }

    #[test]
    fn a_resumed_tasks_clock_counts_its_earlier_runs() {
        let resumed = TaskProgress {
            elapsed_seconds: 12,
            earlier_seconds: 240,
            ..TaskProgress::of("rename Order", "reading a.txt")
        };
        assert!(status_text(&resumed).ends_with(" \u{b7} 4m12s"));
        assert!(home_text(&resumed).ends_with(" \u{b7} 4m12s"));
        assert!(!progress_text(&resumed).contains("4m12s"));
    }

    #[test]
    fn the_cap_is_shown_from_three_quarters_spent() {
        let at = |spent_usd| {
            home_text(&TaskProgress {
                spent_usd,
                ..progress_at_five_of_sixteen()
            })
        };
        assert!(at(1.49).contains("$1.49 \u{b7}"), "{}", at(1.49));
        assert!(at(1.50).contains("$1.50 of $2.00"), "{}", at(1.50));
        assert!(at(1.52).contains("$1.52 of $2.00"), "{}", at(1.52));
    }

    #[test]
    fn a_spend_counted_high_says_so() {
        let counted_high = |spent_usd| {
            progress_text(&TaskProgress {
                spent_usd,
                pricing: Pricing::UnknownCountedHigh,
                ..progress_at_five_of_sixteen()
            })
        };
        assert!(
            counted_high(0.61).ends_with("$0.61 (price unknown, counted high)"),
            "{}",
            counted_high(0.61)
        );
        assert!(
            counted_high(1.80).ends_with("$1.80 of $2.00 (price unknown, counted high)"),
            "{}",
            counted_high(1.80)
        );
    }

    #[test]
    fn with_no_step_list_the_files_written_are_counted() {
        let progress = TaskProgress {
            files_written: 7,
            ..TaskProgress::of("rename Order", "reading a.txt")
        };
        assert_eq!(
            status_text(&progress),
            "rename Order \u{b7} 7 files \u{b7} reading a.txt \u{b7} $0.00 \u{b7} 0s"
        );
        let none_yet = TaskProgress::of("rename Order", "starting");
        assert_eq!(
            status_text(&none_yet),
            "rename Order \u{b7} starting \u{b7} $0.00 \u{b7} 0s"
        );
    }

    #[test]
    fn a_quiet_task_says_so_in_place_of_what_it_does() {
        let progress = TaskProgress {
            standing: Standing::Quiet { seconds: 40 },
            ..progress_at_five_of_sixteen()
        };
        assert_eq!(
            home_text(&progress),
            "5 of 16 \u{b7} no news for 40s \u{b7} $0.61 \u{b7} 4m12s"
        );
    }
}
