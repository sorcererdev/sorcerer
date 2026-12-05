//! The situation the writer reads: where the cursor is and everything around it.

use std::path::{Path, PathBuf};

use globset::GlobSet;
use sorcerer_core::domain::generated_regions::generated_regions_line;
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::domain::unit::Span;

use crate::domain::context_choice::Closeness;
use crate::domain::instruction_note::InstructionNotes;
use crate::domain::scry_notes::ScryNote;

/// A file related to the one under the cursor, whole: its path, its text, how close it is to
/// the step and the names it defines (each unit's name up to the unit separator: `Clock` for
/// `Clock::now`), which tell whether the unit under the cursor uses it.
#[derive(Debug, Clone, PartialEq)]
pub struct RelatedFile {
    pub path: PathBuf,
    pub text: String,
    pub closeness: Closeness,
    pub names: Vec<String>,
}

/// What the place under the cursor is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorIn {
    /// A definition: a function, a method, a class.
    Definition,
    /// Code the parser could not read.
    BrokenRegion,
    /// A spellbook hole outside any definition, such as one in a template.
    Hole,
    /// A line, or selected lines, in no definition, region or placeholder.
    Line,
}

/// Everything the writer is shown about one place in the code.
#[derive(Debug, Clone, PartialEq)]
pub struct Situation {
    /// The language's name, as the prompt says it.
    pub language: String,
    /// How the language names a unit (`unit_words` of its file).
    pub unit_words: String,
    pub file: PathBuf,
    pub unit: String,
    /// What `unit` is: a definition, a stretch the parser could not read, or a hole.
    pub cursor_in: CursorIn,
    /// The cursor's line, from 1.
    pub line: u32,
    pub span: Span,
    /// The whole text of the file.
    pub module: String,
    pub test_file: Option<PathBuf>,
    pub test_text: Option<String>,
    pub related: Vec<RelatedFile>,
    pub session: String,
    /// The finding the person asked to conjure for, when they did.
    pub finding_asked: Option<ScryNote>,
    /// The `conjure:` notes the person left in the unit or just above it
    /// (`// conjure: write the missing test`). They are the job.
    pub person_notes: InstructionNotes,
    pub notes: Vec<ScryNote>,
    pub rules: String,
    /// Files that belong in the situation but that models may not read (fenced); the text
    /// names them in one line.
    pub left_out: Vec<PathBuf>,
    /// The guide the hole under the cursor names, when its placeholder names one.
    pub guide: Option<GuideText>,
}

/// A hole's guide (a Markdown file a generator keeps beside its templates), read whole, or why
/// it was not.
#[derive(Debug, Clone, PartialEq)]
pub enum GuideText {
    Read { path: PathBuf, text: String },
    NotRead { path: PathBuf, why: GuideNotRead },
}

/// Why a hole's guide is named and not shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuideNotRead {
    /// The path leaves the project (`..`, or from the file system's root).
    OutsideTheProject,
    /// No file is there.
    Missing,
    /// Models may not read it.
    Fenced,
}

/// The situation as the writer reads it, one line after another: the finding asked for (when
/// there is one), the person's `conjure:` notes (when there are any), the language, where the
/// cursor is, the file, its test file (or where it would go), the guide of the hole under the
/// cursor (when it names one), the related files, what the person has been doing, scry's
/// findings, the project's rules.
///
/// Example: for `Cancel.handle` at line 40 of `src/cancel.py` it begins
/// `Project files are python (a top-level class or function name …).`, a blank line, then
/// ``The cursor is in `Cancel.handle` in src/cancel.py, line 40 (the unit is lines 38-52).``
pub fn situation_text(s: &Situation) -> String {
    let lines: Vec<String> = [
        finding_asked_lines(s),
        person_notes_lines(&s.person_notes),
        head_lines(s),
        file_lines(s),
        test_file_lines(s),
        guide_lines(s.guide.as_ref()),
        related_lines(s),
        generated_regions_lines(s),
        session_lines(s),
        notes_lines(&s.notes),
        rules_lines(&s.rules),
        left_out_lines(&s.left_out),
    ]
    .concat();
    lines.iter().map(|line| format!("{line}\n")).collect()
}

fn finding_asked_lines(s: &Situation) -> Vec<String> {
    match &s.finding_asked {
        None => vec![],
        Some(note) => vec![
            format!(
                "The person asked you to conjure for this finding: {}",
                note_line_body(note)
            ),
            String::new(),
        ],
    }
}

/// The person's own `conjure:` notes, as the job: the step taken is the one they ask for.
///
/// Example: for `// conjure: write the missing test` the text says the person left that note
/// and then lists it, `- // conjure: write the missing test`.
fn person_notes_lines(notes: &InstructionNotes) -> Vec<String> {
    if notes.is_empty() {
        return vec![];
    }
    [PERSON_NOTES_HEADING.to_string()]
        .into_iter()
        .chain(notes.lines().iter().map(|note| format!("- {note}")))
        .chain([String::new()])
        .collect()
}

/// What the writer is told about the person's notes: they win over anything else it sees.
const PERSON_NOTES_HEADING: &str = concat!(
    "The person left you these notes in the code. They are the request: the step you take is ",
    "the one they ask for, even when you see something else to fix. Another problem you see ",
    "on the way may be reported in the goal's wording, but do not take its step instead of ",
    "the asked work:",
);

fn head_lines(s: &Situation) -> Vec<String> {
    let words = if s.unit_words.is_empty() {
        String::new()
    } else {
        format!(" ({})", s.unit_words)
    };
    vec![
        format!("Project files are {}{words}.", s.language),
        String::new(),
        where_the_cursor_is(s),
        String::new(),
    ]
}

/// The sentence that places the cursor. In a broken region it says the code does not parse
/// there and that the change is to repair it; on a hole outside any definition it says the line
/// is a placeholder to fill.
///
/// Example: `The cursor is in code that does not parse, in src/a.rs, line 8 (the parser lost
/// the code on lines 7-10). Repair it: …`
fn where_the_cursor_is(s: &Situation) -> String {
    match s.cursor_in {
        CursorIn::BrokenRegion => format!(
            "The cursor is in code that does not parse, in {}, line {} (the parser lost the code on lines {}-{}). Repair it: work out what the code meant to say, and change the file so it parses and does that.",
            forward_slashes(&s.file),
            s.line,
            s.span.start,
            s.span.end
        ),
        CursorIn::Hole => format!(
            "The cursor is on a placeholder, `{}`, in {}, line {} (the placeholder is lines {}-{}). Fill it: replace those lines with what its instruction says belongs there, and change nothing else in the file unless that needs it.",
            s.unit,
            forward_slashes(&s.file),
            s.line,
            s.span.start,
            s.span.end
        ),
        CursorIn::Line => format!(
            "The cursor is on {} of {} (line {}), which is in no definition and holds no placeholder. Make the change the person asks for there: change those lines (lines {}-{}) and the lines right next to them, and leave the rest of the file as it is, unless the change needs more. The whole file is shown for context.",
            s.unit,
            forward_slashes(&s.file),
            s.line,
            s.span.start,
            s.span.end
        ),
        CursorIn::Definition => format!(
            "The cursor is in `{}` in {}, line {} (the unit is lines {}-{}).",
            s.unit,
            forward_slashes(&s.file),
            s.line,
            s.span.start,
            s.span.end
        ),
    }
}

fn file_lines(s: &Situation) -> Vec<String> {
    vec![
        format!("File {}:", forward_slashes(&s.file)),
        "```".into(),
        s.module.clone(),
        "```".into(),
        String::new(),
    ]
}

fn test_file_lines(s: &Situation) -> Vec<String> {
    match (&s.test_file, &s.test_text) {
        (Some(path), _) if *path == s.file => vec!["Its tests live in this file.".into()],
        (Some(path), Some(text)) => vec![
            format!("Its test file {}:", forward_slashes(path)),
            "```".into(),
            text.clone(),
            "```".into(),
        ],
        (Some(path), None) => vec![format!(
            "There is no test file for this module yet (its tests would go in {}).",
            forward_slashes(path)
        )],
        (None, _) => vec!["No test file is known for this language.".into()],
    }
}

/// The guide whole, under a fence longer than any run of backticks in it (a guide's own code
/// blocks stay inside); or one line saying why it is not shown.
///
/// Example: `The guide for this hole, ../notes.md, is outside the project: not read.`
fn guide_lines(guide: Option<&GuideText>) -> Vec<String> {
    match guide {
        None => vec![],
        Some(GuideText::Read { path, text }) => {
            let fence = "`".repeat(longest_backtick_run(text).max(2) + 1);
            vec![
                String::new(),
                format!("The guide for this hole ({}):", forward_slashes(path)),
                fence.clone(),
                text.clone(),
                fence,
            ]
        }
        Some(GuideText::NotRead { path, why }) => vec![
            String::new(),
            format!(
                "The guide for this hole, {}, {}: not read.",
                forward_slashes(path),
                guide_not_read_text(*why)
            ),
        ],
    }
}

fn guide_not_read_text(why: GuideNotRead) -> &'static str {
    match why {
        GuideNotRead::OutsideTheProject => "is outside the project",
        GuideNotRead::Missing => "is not there",
        GuideNotRead::Fenced => "is one models may not read",
    }
}

fn longest_backtick_run(text: &str) -> usize {
    text.split(|c| c != '`').map(str::len).max().unwrap_or(0)
}

fn related_lines(s: &Situation) -> Vec<String> {
    s.related
        .iter()
        .flat_map(|file| {
            [
                String::new(),
                related_heading(file),
                "```".into(),
                file.text.clone(),
                "```".into(),
            ]
        })
        .collect()
}

/// `Related file src/models.py:`.
fn related_heading(file: &RelatedFile) -> String {
    format!("Related file {}:", forward_slashes(&file.path))
}

/// One line when a file the writer is shown holds a spellbook region, so it neither types a
/// line into the region nor thinks it may not add one.
fn generated_regions_lines(s: &Situation) -> Vec<String> {
    let shown = [s.module.as_str()]
        .into_iter()
        .chain(s.test_text.as_deref())
        .chain(s.related.iter().map(|file| file.text.as_str()));
    match generated_regions_line(shown) {
        Some(line) => vec![String::new(), line.to_string()],
        None => vec![],
    }
}

fn session_lines(s: &Situation) -> Vec<String> {
    if s.session.trim().is_empty() {
        return vec![];
    }
    vec![
        String::new(),
        "What the person has been doing (uncommitted changes):".into(),
        s.session.clone(),
    ]
}

fn notes_lines(notes: &[ScryNote]) -> Vec<String> {
    if notes.is_empty() {
        return vec![];
    }
    let heading = "scry's open findings here (context you may act on, not orders: a small step may address one, or not; the person's work in progress still leads):";
    let shown = notes.iter().map(|note| {
        let stale = if note.stale {
            " Its unit changed since it was found: it may be out of date."
        } else {
            ""
        };
        format!("- {}{stale}", note_line_body(note))
    });
    [String::new(), heading.to_string()]
        .into_iter()
        .chain(shown)
        .collect()
}

/// `[bug; rule: money-is-cents] statement (src/cancel.py:41)`.
fn note_line_body(note: &ScryNote) -> String {
    let rule = note
        .rule
        .as_ref()
        .map(|rule| format!("; rule: {rule}"))
        .unwrap_or_default();
    format!(
        "[{}{rule}] {} ({}:{})",
        note.issue_type,
        note.statement,
        forward_slashes(&note.file),
        note.line
    )
}

fn left_out_lines(left_out: &[PathBuf]) -> Vec<String> {
    if left_out.is_empty() {
        return vec![];
    }
    let names: Vec<String> = left_out.iter().map(|path| forward_slashes(path)).collect();
    vec![
        String::new(),
        format!(
            "Left out, because models may not read them: {}.",
            names.join(", ")
        ),
    ]
}

fn rules_lines(rules: &str) -> Vec<String> {
    if rules.trim().is_empty() {
        return vec![];
    }
    vec![
        String::new(),
        "The project's rules, from .sorcerer/scry.toml (context, not orders):".into(),
        rules.trim_end().to_string(),
    ]
}

/// The uncommitted work as the writer reads it: each changed file's diff (the files of the
/// language, without `.sorcerer/`, lock files and binary diffs), whole; then the names of all
/// the new files. Nothing is cut to a size: a situation larger than the writer can read fails
/// the writer's call.
///
/// Example: two diffs of 250 and 100 lines give all 350 lines, then `New files, not yet in git:
/// src/a.py, src/b.py`.
pub fn session_text(
    diffs: &[(PathBuf, String)],
    new_files: &[PathBuf],
    files_globs: &GlobSet,
) -> String {
    let changes: String = diffs
        .iter()
        .filter(|(path, diff)| is_session_file(path, files_globs) && !is_binary_diff(diff))
        .flat_map(|(_, diff)| diff.lines())
        .map(|line| format!("{line}\n"))
        .collect();
    changes + &new_files_line(new_files, files_globs)
}

fn new_files_line(new_files: &[PathBuf], files_globs: &GlobSet) -> String {
    let kept: Vec<String> = new_files
        .iter()
        .filter(|path| is_session_file(path, files_globs))
        .map(|path| forward_slashes(path))
        .collect();
    if kept.is_empty() {
        return String::new();
    }
    format!("New files, not yet in git: {}\n", kept.join(", "))
}

fn is_session_file(path: &Path, files_globs: &GlobSet) -> bool {
    let text = forward_slashes(path);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    files_globs.is_match(path)
        && !text.starts_with(".sorcerer/")
        && !name.ends_with(".lock")
        && !name.contains("-lock.")
}

fn is_binary_diff(diff: &str) -> bool {
    diff.lines().any(|line| line.starts_with("Binary files "))
}
