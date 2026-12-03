//! A plan: every file a generation would write, with its text, and every hole, decided before
//! anything is written. Also the rules a planned path keeps, and why a plan stops.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sorcerer_core::domain::fnv::fnv64_hex;

use crate::domain::aggregate_record::{RecordProblem, record_problem_text};
use crate::domain::change::{Hunk, TextChange, added_and_removed, changes_between, hunks};
use crate::domain::holes::{Hole, HoleOrigin};
use crate::domain::inputs::{InputStop, input_stop_text};
use crate::domain::owned_files::{OWNED_FILES, is_owned_files_path};
use crate::domain::region::REGIONS_FILE;
use crate::domain::timestamp::Timestamp;

/// What a generation would do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Plan {
    /// Eight hex digits naming this plan (and the generation, once applied).
    pub id: String,
    pub generator: String,
    pub inputs: BTreeMap<String, String>,
    pub files: Vec<PlannedFile>,
    /// Every hole, derived ones included, in the order they first appear.
    pub holes: Vec<Hole>,
    /// The finding this plan fixes, when it is a fix.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<FixOrigin>,
    /// One-line hints the plan ends with: a region not set up in a file it could keep, or
    /// `regions.toml` not loading.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// The `timestamp` spellbook issued for this plan, kept as the project's last once the plan
    /// is applied; `None` when the person gave one (`--set timestamp=…`) or the plan is a sync.
    #[serde(skip)]
    pub issued_timestamp: Option<Timestamp>,
}

/// The finding a fix answers, and which of its rule's fixes it is (from 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FixOrigin {
    pub rule: String,
    pub file: String,
    pub line: u32,
    pub fingerprint: String,
    pub index: usize,
    pub label: String,
}

impl Plan {
    /// The holes someone has to fill: those a placeholder stands in.
    pub fn placeholder_holes(&self) -> Vec<&Hole> {
        self.holes
            .iter()
            .filter(|hole| hole.source == HoleOrigin::Placeholder)
            .collect()
    }

    /// The holes the inputs filled.
    pub fn derived_holes(&self) -> Vec<&Hole> {
        self.holes
            .iter()
            .filter(|hole| hole.source == HoleOrigin::Derived)
            .collect()
    }

    /// The files the plan writes.
    pub fn new_files(&self) -> Vec<&PlannedFile> {
        self.files
            .iter()
            .filter(|file| file.status == FileStatus::New)
            .collect()
    }

    /// The files the plan changes.
    pub fn changed_files(&self) -> Vec<&PlannedFile> {
        self.files
            .iter()
            .filter(|file| file.status == FileStatus::Changed)
            .collect()
    }
}

/// One file of a plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlannedFile {
    /// Relative to the root, with `/`.
    pub path: String,
    pub status: FileStatus,
    /// The text to write (for a changed file, its text after the plan); empty for a skipped file.
    pub text: String,
    pub lines: u32,
    /// For a changed file: the changes against `before`, whole lines, and the diff to show.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<TextChange>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hunks: Vec<Hunk>,
    /// For a changed file: its text when the plan was made, which it must still have when the
    /// plan is applied.
    #[serde(skip)]
    pub before: String,
    /// For a changed file: how many lines the plan adds and removes.
    #[serde(skip_serializing_if = "is_zero")]
    pub added: u32,
    #[serde(skip_serializing_if = "is_zero")]
    pub removed: u32,
    /// The owned region(s) whose block the plan rewrites in this file, by name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    /// For a region set up by `sync --init`: how many items its block holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub set_up: Option<u32>,
    /// For a new file copied from a generator's `files/` that is not UTF-8 text (a font, an
    /// image): its bytes, written instead of `text` (which is empty). JSON shows the byte count.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binary: Option<BinaryBody>,
    /// For an aggregate's record (`.sorcerer/spellbook/records/…`): the root it remembers.
    /// Spellbook writes it itself, past the fence on `.sorcerer/`; it holds no units and is
    /// never a region.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record_of: Option<String>,
    /// For a file spellbook owns, written whole: the generator that owns it, and what a person
    /// changes instead of the file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owned: Option<OwnedMark>,
}

/// Who owns a file a plan writes whole, and what to change instead of it.
///
/// Example: `{ generator: "persistence", made_from: "Workout" }` for `workout_rows.rs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OwnedMark {
    pub generator: String,
    /// The root it is made from, or, when its generator reads none, its inputs (`its inputs`).
    pub made_from: String,
}

/// A binary file's bytes. It serializes as its length, so a plan's JSON says
/// `"binary": 15360` rather than carrying the font.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinaryBody(pub Vec<u8>);

impl Serialize for BinaryBody {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(self.0.len() as u64)
    }
}

fn is_zero(count: &u32) -> bool {
    *count == 0
}

impl PlannedFile {
    /// A file the plan writes new.
    pub fn new_file(path: String, text: String) -> PlannedFile {
        PlannedFile {
            lines: line_count(&text),
            path,
            status: FileStatus::New,
            text,
            changes: Vec::new(),
            hunks: Vec::new(),
            before: String::new(),
            added: 0,
            removed: 0,
            region: None,
            set_up: None,
            binary: None,
            record_of: None,
            owned: None,
        }
    }

    /// A new file copied byte for byte: as text when its bytes are UTF-8 (so it is shown and
    /// parse-checked like any file), else as a binary file with no lines.
    ///
    /// Example: a minified `htmx.min.js` becomes a text file of one line; a `.woff2` font a
    /// binary file of its 15360 bytes.
    pub fn copied(path: String, bytes: Vec<u8>) -> PlannedFile {
        match String::from_utf8(bytes) {
            Ok(text) => PlannedFile::new_file(path, text),
            Err(not_text) => PlannedFile {
                binary: Some(BinaryBody(not_text.into_bytes())),
                ..PlannedFile::new_file(path, String::new())
            },
        }
    }

    /// The bytes to write for a new file: its binary body, or its text.
    pub fn bytes(&self) -> &[u8] {
        match &self.binary {
            Some(BinaryBody(bytes)) => bytes,
            None => self.text.as_bytes(),
        }
    }

    /// A file that is there, changed from `before` to `after`: its changes and diff worked out.
    /// The same text both times is a file left unchanged.
    pub fn changed(path: String, before: String, after: String) -> PlannedFile {
        if before == after {
            return PlannedFile::left(path, FileStatus::Unchanged);
        }
        let hunks = hunks(&before, &after);
        let (added, removed) = added_and_removed(&hunks);
        PlannedFile {
            lines: line_count(&after),
            changes: changes_between(&before, &after),
            hunks,
            added: u32::try_from(added).unwrap_or(u32::MAX),
            removed: u32::try_from(removed).unwrap_or(u32::MAX),
            path,
            status: FileStatus::Changed,
            text: after,
            before,
            region: None,
            set_up: None,
            binary: None,
            record_of: None,
            owned: None,
        }
    }

    /// Whether the file is spellbook's own, written past the fence on `.sorcerer/`: an
    /// aggregate's record, or the list of owned files. Such a file holds no units, is never a
    /// region, and is written last, only when every other file was.
    pub fn is_spellbooks_own(&self) -> bool {
        self.record_of.is_some() || is_owned_files_path(std::path::Path::new(&self.path))
    }

    /// This file as one spellbook owns.
    pub fn as_owned(self, mark: OwnedMark) -> PlannedFile {
        PlannedFile {
            owned: Some(mark),
            ..self
        }
    }

    /// This file as the record of a root's aggregate.
    pub fn as_record_of(self, root: &str) -> PlannedFile {
        PlannedFile {
            record_of: Some(root.to_string()),
            ..self
        }
    }

    /// Whether the plan leaves this file as it is: skipped, or every edit to it in place already.
    pub fn leaves_the_code_as_it_is(&self) -> bool {
        matches!(self.status, FileStatus::Skipped | FileStatus::Unchanged)
    }

    /// A file the plan leaves as it is: skipped (there already) or unchanged (every insert's
    /// `unless` holds).
    pub fn left(path: String, status: FileStatus) -> PlannedFile {
        PlannedFile {
            path,
            status,
            text: String::new(),
            lines: 0,
            changes: Vec::new(),
            hunks: Vec::new(),
            before: String::new(),
            added: 0,
            removed: 0,
            region: None,
            set_up: None,
            binary: None,
            record_of: None,
            owned: None,
        }
    }
}

/// Whether a planned file is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileStatus {
    New,
    /// It is there already and the edit says `on_exists = "skip"`.
    Skipped,
    /// It is there and the plan changes some of its lines.
    Changed,
    /// It is there and every edit to it is in place already (its `unless` holds).
    Unchanged,
}

/// What a plan with nothing to do was: a fix, or a generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    Fix,
    Generation,
}

/// Why a plan stopped before anything was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanStop {
    Input(InputStop),
    /// The aggregate's record on disk does not read: the plan would rewrite it whole and lose
    /// what it says of the other steps, so it stops and leaves the file for the person.
    RecordUnreadable(RecordProblem),
    /// No generator by that name, or one that did not load.
    Generator(String),
    PathRefused {
        path: String,
        why: String,
    },
    Exists {
        path: String,
    },
    DoesNotParse {
        template: String,
        file: String,
        line: u32,
    },
    NoLanguageForHole {
        path: String,
        hole: String,
    },
    Template(String),
    /// The finding a fix answers is no longer on that line.
    FindingGone {
        file: String,
        line: u32,
        rule: String,
    },
    /// The fix's `replace` names no node kind around the finding.
    NoReplaceCase {
        kind: String,
    },
    /// An insert's file is not there, or none of its phrases resolves.
    Anchor {
        edit: String,
        file: String,
        why: String,
    },
    /// Every edit is in place already and nothing is new.
    NothingToDo(Applied),
    /// A `[[refuse]]` of the generator holds for these values: the generator's name and each
    /// sentence, as the pack wrote it.
    Refused {
        generator: String,
        sentences: Vec<String>,
    },
    /// A region's markers in a file are not a pair: the line (from 1) of the first one found.
    RegionBroken {
        file: String,
        line: u32,
        why: String,
    },
    /// Rewriting a file's regions would remove a line no block adopted: the line (from 1) in
    /// the file as it was, and its text.
    RegionWouldLoseLine {
        regions: String,
        file: String,
        line: u32,
        text: String,
    },
    /// `regions.toml` did not load: the sentence naming the region and the key.
    RegionsDoNotLoad(String),
    /// No region has that name.
    RegionNotThere {
        name: String,
        known: Vec<String>,
    },
    /// An owned create meets a file that is there and that spellbook does not own (no entry in
    /// `owned.toml`, or no owned line on top): only `spellbook sync --own` takes it over.
    OwnedNotRegistered {
        path: String,
        generator: String,
    },
    /// An owned file's language has no comment marks (or no language covers it), so it cannot
    /// carry the line saying spellbook owns it.
    OwnedNeedsComments {
        path: String,
    },
    /// `owned.toml` does not read: the sentence naming where.
    OwnedFilesUnreadable(String),
    /// A region cannot be kept in one of its files: no comment syntax, a `comment` where the
    /// language has one, a glob that does not fill.
    Region {
        name: String,
        file: String,
        why: String,
    },
}

/// "`.sorcerer/spellbook/records/workouts.workout.toml: unknown field `colour`, …: fix it or
/// delete it (…)`".
fn record_unreadable_text(problem: &RecordProblem) -> String {
    format!(
        "{}: fix it or delete it (a step rewrites the record whole, and would lose what it says \
         of the other steps)",
        record_problem_text(problem)
    )
}

/// The stop as one sentence.
///
/// Example: `src/x/cancel_table.py is there already (on_exists = "skip" would leave it)`.
pub fn plan_stop_text(stop: &PlanStop) -> String {
    match stop {
        PlanStop::Input(stop) => input_stop_text(stop),
        PlanStop::RecordUnreadable(problem) => record_unreadable_text(problem),
        PlanStop::Generator(why) | PlanStop::Template(why) => why.clone(),
        PlanStop::PathRefused { path, why } => format!("{path}: {why}; nothing was written"),
        PlanStop::Exists { path } => format!(
            "{path} is there already; nothing was written (on_exists = \"skip\" would leave it)"
        ),
        PlanStop::DoesNotParse {
            template,
            file,
            line,
        } => {
            format!("{file} would not parse at line {line} (from {template}); nothing was written")
        }
        PlanStop::NoLanguageForHole { path, hole } => {
            format!("no language covers {path}, so its hole {hole} has no placeholder")
        }
        PlanStop::FindingGone { file, line, rule } => format!(
            "{file}:{line} has no {rule} finding any more; nothing to fix (run `spellbook check`)"
        ),
        PlanStop::NoReplaceCase { kind } => format!(
            "the finding is a `{kind}`, and no `replace` case of the fix names a node around it; nothing was written"
        ),
        PlanStop::Anchor { edit, file, why } => {
            format!("{edit} ({file}): {why}; nothing was written")
        }
        PlanStop::NothingToDo(Applied::Fix) => "nothing to do: the fix is already applied".into(),
        PlanStop::NothingToDo(Applied::Generation) => {
            "nothing to do: every edit is in the code already".into()
        }
        PlanStop::RegionBroken { file, line, why } => {
            format!("{file}:{line}: {why}; nothing was written (fix the markers by hand)")
        }
        PlanStop::RegionWouldLoseLine {
            regions,
            file,
            line,
            text,
        } => format!(
            "{file}:{line}: syncing region {regions} would lose this line (`{text}`), which no block adopts; nothing was written"
        ),
        PlanStop::Refused {
            generator,
            sentences,
        } => refused_text(generator, sentences),
        PlanStop::RegionsDoNotLoad(why) => why.clone(),
        PlanStop::RegionNotThere { name, known } => region_not_there_text(name, known),
        PlanStop::Region { name, file, why } => {
            format!("{REGIONS_FILE}: region {name}, in {file}: {why}; nothing was written")
        }
        PlanStop::OwnedNotRegistered { path, generator } => {
            owned_not_registered_text(path, generator)
        }
        PlanStop::OwnedNeedsComments { path } => format!(
            "{path} cannot be owned: its language has no comments, so the file cannot carry the \
             line saying spellbook owns it; nothing was written"
        ),
        PlanStop::OwnedFilesUnreadable(why) => format!(
            "{why}: fix it (spellbook writes {OWNED_FILES} whole, and would lose what it says of \
             the other files)"
        ),
    }
}

/// What a refused generation says: the generator, then each of the pack's sentences on a line
/// of its own.
///
/// Example: `Persistence does not write this, so nothing was written:` and below it `-
/// Workout.sets.load.Added.tags is a table under an enum's variant: move the list out of the
/// enum`.
fn refused_text(generator: &str, sentences: &[String]) -> String {
    format!(
        "{generator} does not write this, so nothing was written:{}",
        sentence_lines(sentences)
    )
}

/// Each of a refusal's sentences on a line of its own, under the line that leads them:
/// `\n  - Workout.sets.load.Added.tags is a table under an enum's variant: …`.
pub fn sentence_lines(sentences: &[String]) -> String {
    sentences
        .iter()
        .map(|sentence| format!("\n  - {sentence}"))
        .collect()
}

/// "src/x_rows.rs is there, and spellbook does not own it; nothing was written (to have
/// spellbook own it, run spellbook sync --own persistence with the same --set …; --plan shows
/// the difference first)".
fn owned_not_registered_text(path: &str, generator: &str) -> String {
    format!(
        "{path} is there, and spellbook does not own it; nothing was written (to have spellbook \
         own it, run spellbook sync --own {generator} with the same --set …; --plan shows the \
         difference first)"
    )
}

fn region_not_there_text(name: &str, known: &[String]) -> String {
    if known.is_empty() {
        return format!("no region named {name}: {REGIONS_FILE} declares none");
    }
    format!(
        "no region named {name} (the regions are: {})",
        known.join(", ")
    )
}

/// A path as a generator wrote it, kept only when it stays inside the project: not absolute,
/// no `..` climbing out, `.` and empty parts dropped. The result is written with `/`.
///
/// Example: `src/./a//b.x` is `src/a/b.x`; `../x` and `/x` and `C:\x` are refused.
pub fn relative_path(text: &str) -> Result<String, String> {
    let has_drive = text.len() >= 2 && text.as_bytes()[1] == b':';
    if text.starts_with(['/', '\\']) || has_drive {
        return Err("an absolute path; a generator writes paths inside the project".into());
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in text.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts
                    .pop()
                    .ok_or_else(|| "the path leaves the project".to_string())?;
            }
            name => parts.push(name),
        }
    }
    if parts.is_empty() {
        return Err("the path names no file".into());
    }
    Ok(parts.join("/"))
}

/// A plan's id: the first eight hex digits of a hash of the generator, its inputs and the time.
pub fn plan_id(generator: &str, inputs: &BTreeMap<String, String>, at: &str) -> String {
    let inputs: Vec<String> = inputs.iter().map(|(k, v)| format!("{k}={v}")).collect();
    let key = format!("{generator}\n{}\n{at}", inputs.join("\n"));
    fnv64_hex(key.as_bytes())[..8].to_string()
}

/// How many lines a text has.
pub fn line_count(text: &str) -> u32 {
    u32::try_from(text.lines().count()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_in_the_project() {
        assert_eq!(relative_path("src/./a//b.x"), Ok("src/a/b.x".into()));
        assert_eq!(relative_path("src/a/../b.x"), Ok("src/b.x".into()));
        for outside in ["../x", "/abs/x", "C:\\x", "\\x", "a/../../x", ""] {
            assert!(relative_path(outside).is_err(), "{outside}");
        }
    }

    #[test]
    fn the_id_is_eight_hex_digits_and_depends_on_the_time() {
        let inputs = BTreeMap::from([("a".to_string(), "b".to_string())]);
        let one = plan_id("g", &inputs, "t1");
        assert_eq!(one.len(), 8);
        assert_ne!(one, plan_id("g", &inputs, "t2"));
    }
}
