//! The marks a landed change shows: one Information diagnostic on the first changed line of
//! each file (a change of no files: on the line asked), from source `conjure`, carrying the change's id, so the editor hands the id back
//! when the person asks for the actions on the line. The words are built last in the file.

use std::path::PathBuf;

use lsp_types::{Diagnostic, DiagnosticSeverity, NumberOrString, Position, Range};
use serde_json::Value;

use super::changes::{LandedChange, LandedFile};
use crate::domain::retry_drops::{quiet_drops_text, said_drops_text};

/// One mark: which change, in which file (as the editor names it), on which line (from 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Mark {
    pub change_id: String,
    pub path: PathBuf,
    pub line: u32,
    pub kind: MarkKind,
}

/// What a mark says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MarkKind {
    /// On the file the change was asked in: the goal, the model, the cost, the time, whether
    /// it parses, the other files.
    Main,
    /// On each other changed file: which file the change was asked in, and its goal.
    Other,
    /// On the line the person asked on when the writer changed nothing.
    NoChange,
}

/// The marks of a change: the main one on its main file, one on each other file; a change of
/// no files has one mark, on the line it was asked on.
pub(super) fn marks_of(change: &LandedChange) -> Vec<Mark> {
    let mark = |path: &PathBuf, line, kind| Mark {
        change_id: change.id.clone(),
        path: path.clone(),
        line,
        kind,
    };
    let Some(main) = change.main_file() else {
        return vec![mark(
            &change.asked_path,
            change.ask.line,
            MarkKind::NoChange,
        )];
    };
    let others = change
        .other_files(main)
        .map(|file| mark(&file.editor_path, file.first_changed_line, MarkKind::Other));
    std::iter::once(mark(
        &main.editor_path,
        main.first_changed_line,
        MarkKind::Main,
    ))
    .chain(others)
    .collect()
}

/// The mark as the editor shows it, over the whole of its line in `text` (the file as it is
/// now).
pub(super) fn mark_diagnostic(mark: &Mark, change: &LandedChange, text: &str) -> Diagnostic {
    let line = mark.line.saturating_sub(1);
    let length = text
        .lines()
        .nth(line as usize)
        .map_or(0, |words| words.encode_utf16().count() as u32);
    let (code, message) = match mark.kind {
        MarkKind::Main => ("change", main_text(change)),
        MarkKind::Other => ("change", other_text(change, &mark.path)),
        MarkKind::NoChange => ("no-change", no_change_text(change)),
    };
    Diagnostic {
        range: Range {
            start: Position::new(line, 0),
            end: Position::new(line, length),
        },
        severity: Some(DiagnosticSeverity::INFORMATION),
        code: Some(NumberOrString::String(code.into())),
        source: Some("conjure".into()),
        message,
        data: Some(Value::String(change.id.clone())),
        ..Diagnostic::default()
    }
}

// The words of the marks.

/// `conjured: fill total · haiku · $0.001 · 4 s · parses · also changed: b.py · not written: .env`,
/// then what a rules retry dropped: `· dropped: std::fs::write in seat.rs (looks unintended) ·
/// dropped on purpose: helper in seat.rs (moved elsewhere)`.
fn main_text(change: &LandedChange) -> String {
    let Some(main) = change.main_file() else {
        return no_change_text(change);
    };
    let others: Vec<String> = change.other_files(main).map(LandedFile::name).collect();
    let also = if others.is_empty() {
        String::new()
    } else {
        format!(" · also changed: {}", others.join(", "))
    };
    let not_written = if change.not_written.is_empty() {
        String::new()
    } else {
        format!(" · not written: {}", change.not_written.join(", "))
    };
    format!(
        "{} · {} · ${:.3} · {:.0} s · {}{also}{not_written}{}{}",
        done_text(change),
        change.model,
        change.cost.unwrap_or(0.0),
        change.seconds,
        parses_text(main),
        drops_text(change),
        note_text(change)
    )
}

/// Every drop of a rules retry, the ones Jev called legitimate after the others; empty when
/// there are none.
fn drops_text(change: &LandedChange) -> String {
    [
        said_drops_text(&change.retry_drops),
        quiet_drops_text(&change.retry_drops),
    ]
    .iter()
    .filter(|part| !part.is_empty())
    .map(|part| format!(" · {part}"))
    .collect()
}

/// `conjured: fill total`: the goal, said as done. The goal's first letter is lowered when its
/// second is lower case, so `Replace the loop` reads `conjured: replace the loop` and `HTTP
/// client` stays as it is.
fn done_text(change: &LandedChange) -> String {
    format!("conjured: {}", lowered_first_letter(&change.goal_text()))
}

/// `Replace x` becomes `replace x`; `HTTP x` and `(no goal given)` stay.
fn lowered_first_letter(text: &str) -> String {
    let mut letters = text.chars();
    match (letters.next(), letters.next()) {
        (Some(first), Some(second)) if first.is_uppercase() && second.is_lowercase() => {
            first.to_lowercase().chain(text.chars().skip(1)).collect()
        }
        _ => text.to_string(),
    }
}

/// `conjured with a.py: fill total`, and ` · does not parse (line 3)` when the file does not.
fn other_text(change: &LandedChange, path: &PathBuf) -> String {
    let asked = change
        .asked
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let broken = change
        .files
        .iter()
        .find(|file| &file.editor_path == path)
        .and_then(|file| file.parse_errors.first())
        .map_or_else(String::new, |line| {
            format!(" · does not parse (line {line})")
        });
    format!(
        "conjured with {asked}: {}{broken}{}",
        lowered_first_letter(&change.goal_text()),
        note_text(change)
    )
}

/// Why the change can no longer be undone, when it cannot: ` · kept: a file was saved, so no
/// Undo`.
fn note_text(change: &LandedChange) -> &str {
    change.note.as_deref().unwrap_or("")
}

/// `no change · total needs nothing`.
fn no_change_text(change: &LandedChange) -> String {
    format!("no change · {}", change.goal_text())
}

/// `parses`, `does not parse (line 12)`, or `not parsed` for a file no grammar covers.
fn parses_text(file: &LandedFile) -> String {
    match (file.parsed, file.parse_errors.first()) {
        (false, _) => "not parsed".into(),
        (true, None) => "parses".into(),
        (true, Some(line)) => format!("does not parse (line {line})"),
    }
}

#[cfg(test)]
mod tests {
    use super::lowered_first_letter;

    #[test]
    fn a_goal_is_lowered_only_when_its_second_letter_is_lower_case() {
        assert_eq!(lowered_first_letter("Replace x"), "replace x");
        assert_eq!(lowered_first_letter("HTTP x"), "HTTP x");
        assert_eq!(lowered_first_letter("fill total"), "fill total");
        assert_eq!(lowered_first_letter(""), "");
    }
}
