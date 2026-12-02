//! How the commands print rows.

use crate::domain::inputs::{InputStop, LayoutFix};
use crate::domain::plan::{FileStatus, Plan, PlannedFile};
use crate::domain::writers_of::{Maker, generators_writing_to};
use crate::ports::generators::Generators;

/// Rows as columns, each column as wide as its widest cell, two spaces apart, each line
/// indented by `indent` and with no space at its end.
///
/// Example: `columns("  ", &[vec!["field", "a.x:10"], vec!["handle", "a.x:30"]])` is
/// `"  field   a.x:10\n  handle  a.x:30\n"`.
pub(super) fn columns(indent: &str, rows: &[Vec<String>]) -> String {
    let count = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<usize> = (0..count)
        .map(|column| {
            rows.iter()
                .filter_map(|row| row.get(column))
                .map(|cell| cell.chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    rows.iter()
        .map(|row| {
            let padded: Vec<String> = row
                .iter()
                .zip(&widths)
                .map(|(cell, width)| format!("{cell:<width$}"))
                .collect();
            format!("{indent}{}\n", padded.join("  ").trim_end())
        })
        .collect()
}

/// `1 hole`, `3 holes`.
pub(super) fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// A planned file's row: `+` new with its length, `~` changed with its counts (and the region
/// that rewrote it), `=` left as it is.
///
/// Example: `["~ src/a/mod.x", "(region modules: +1 −0)"]`, or for a region `sync --init` set
/// up, `["~ src/a/mod.x", "(region modules: set up, 3 items)"]`.
pub(super) fn file_row(file: &PlannedFile) -> Vec<String> {
    match file.status {
        FileStatus::New => vec![format!("+ {}", file.path), new_file_size_text(file)],
        FileStatus::Changed => vec![format!("~ {}", file.path), changed_text(file)],
        FileStatus::Skipped => vec![format!("= {}", file.path), "(exists, skipped)".into()],
        FileStatus::Unchanged => vec![format!("= {}", file.path), "(unchanged)".into()],
    }
}

/// `(30 lines)`, or for a binary file copied unchanged `(binary, 15360 bytes)`.
fn new_file_size_text(file: &PlannedFile) -> String {
    match &file.binary {
        Some(binary) => format!("(binary, {} bytes)", binary.0.len()),
        None => format!("({} lines)", file.lines),
    }
}

fn changed_text(file: &PlannedFile) -> String {
    let counts = format!("+{} \u{2212}{}", file.added, file.removed);
    if let Some(owned) = &file.owned {
        return format!("(owned by {}: {counts})", owned.generator);
    }
    match (&file.region, file.set_up) {
        (None, _) => format!("({counts})"),
        (Some(region), None) => format!("(region {region}: {counts})"),
        (Some(region), Some(items)) => {
            format!(
                "(region {region}: set up, {})",
                count(items as usize, "item", "items")
            )
        }
    }
}

/// A changed file's diff: its path, then each hunk's header and lines.
pub(super) fn hunks_text(file: &PlannedFile) -> String {
    let mut text = format!("--- {}\n", file.path);
    for hunk in &file.hunks {
        text.push_str(&hunk.header);
        text.push('\n');
        for line in &hunk.lines {
            text.push_str(line);
            text.push('\n');
        }
    }
    text
}

/// The plan's notes, one line each (a region not set up, regions not refreshed).
pub(super) fn notes_text(plan: &Plan) -> String {
    plan.notes.iter().map(|note| format!("{note}\n")).collect()
}

/// What to do about a stop on an input, one indented line; none when the stop is not about an
/// input, or no value of it can mend the stop (a tables input whose aggregate refers to a root
/// with no repository yet: the stop's own sentence says what to do). An input to give is `give it with --set port=VALUE`. An enum with nothing to choose
/// from names the generators that could make what it looks for, each with the inputs already
/// known that it takes.
///
/// Example: `  make one first: spellbook new port --set feature=progress` or, when no generator
/// writes there, `  no generator in this project writes there: create one first`.
pub(super) fn input_hint_text(stop: &InputStop, generators: &dyn Generators) -> Option<String> {
    let input = stop.input()?;
    if matches!(
        stop,
        InputStop::Layout {
            fix: LayoutFix::TheProject,
            ..
        }
    ) {
        return None;
    }
    let InputStop::NoChoices { query, .. } = stop else {
        return Some(give_it_text(input, stop.choices()));
    };
    let loaded: Vec<_> = generators.all().into_iter().flatten().collect();
    let makers = generators_writing_to(query, &loaded);
    Some(if makers.is_empty() {
        "  no generator in this project writes there: create one first".to_string()
    } else {
        let commands: Vec<String> = makers.iter().map(make_command_text).collect();
        format!("  make one first: {}", commands.join(" or "))
    })
}

/// How to give an input on the command line, with its choices when it has some.
///
/// Example: `  give it with --set service=VALUE (booking, kitchen)`.
fn give_it_text(input: &str, choices: &[String]) -> String {
    if choices.is_empty() {
        format!("  give it with --set {input}=VALUE")
    } else {
        format!(
            "  give it with --set {input}=VALUE ({})",
            choices.join(", ")
        )
    }
}

/// `spellbook new port --set feature=progress`. A value a shell could read otherwise (one with a
/// space, a `?` or a quote) is put in single quotes: `--set 'fields=note:text?'`.
fn make_command_text(maker: &Maker) -> String {
    let sets: String = maker
        .inputs
        .iter()
        .map(|(name, value)| format!(" --set {}", shell_word(&format!("{name}={value}"))))
        .collect();
    format!("spellbook new {}{sets}", maker.generator)
}

fn shell_word(text: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_-.,:/=+@%".contains(c);
    if text.chars().all(plain) {
        text.to_string()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}
