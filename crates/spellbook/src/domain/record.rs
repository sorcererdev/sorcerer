//! What spellbook remembers: one record per applied generation (`generations.jsonl`), and the
//! holes still open (`holes.json`).

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sorcerer_core::domain::fingerprint::Fingerprint;
use sorcerer_core::domain::unit::Unit;
use sorcerer_core::domain::versioned::Versioned;

use crate::domain::change::added_lines;
use crate::domain::holes::{Hole, HoleOrigin};
use crate::domain::plan::{FileStatus, Plan, PlannedFile};

/// The version written on each line of `generations.jsonl`.
pub const RECORD_VERSION: u32 = 1;

/// One applied generation, as one line of `generations.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenerationRecord {
    pub version: u32,
    pub id: String,
    pub at: DateTime<Utc>,
    pub generator: String,
    pub inputs: BTreeMap<String, String>,
    pub files: Vec<RecordedFile>,
    pub holes: Vec<Hole>,
    /// The finding a fix answered, when the generation was a fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<RecordedFix>,
    /// The files that were there and were changed, with how many lines were added and removed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<ChangedFile>,
}

/// The finding a fix answered: its rule, where it was, its fingerprint, and which fix (from 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedFix {
    pub rule: String,
    pub file: String,
    pub line: u32,
    pub fingerprint: String,
    pub index: usize,
}

/// A file a generation changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedFile {
    pub path: String,
    pub added: u32,
    pub removed: u32,
    /// The region(s) whose block was rewritten in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
}

/// A file a generation wrote or left as it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedFile {
    pub path: String,
    pub lines: u32,
    pub status: FileStatus,
    /// The units the generation wrote whole in this file (see [`units_written`]). scry skips a
    /// unit whose name and fingerprint are still one of these. A record written before
    /// spellbook kept them has none, so nothing in its files counts as generated.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub units: Vec<RecordedUnit>,
}

/// A unit a generation wrote whole: its name, qualified as core's `units_of` names it
/// (`Order.cancel`), and the fingerprint of its text as written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedUnit {
    pub name: String,
    pub fingerprint: Fingerprint,
}

/// The units each kept file of a plan holds that the generation wrote whole, by path. A file
/// with none is left out.
pub type UnitsWritten = BTreeMap<String, Vec<RecordedUnit>>;

/// A hole whose placeholder is still in the code, at one place: a row of `holes.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenHole {
    /// The id of the generation that left it.
    pub generation: String,
    pub generator: String,
    pub file: String,
    pub line: u32,
    pub name: String,
    pub kind: String,
    pub instruction: String,
    /// The code that stands in the hole until it is filled: how it is found again.
    pub placeholder: String,
    /// The signs beside the placeholder on its line (see `HolePlace::edges`).
    #[serde(default)]
    pub edges: String,
    /// The pieces of the placeholder's line around the holes on it (see `HolePlace::frame`).
    #[serde(default)]
    pub frame: Vec<String>,
}

/// `holes.json`: the open holes, by file then line.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HolesFile {
    pub holes: Vec<OpenHole>,
}

impl Versioned for HolesFile {
    const VERSION: u32 = 1;
}

/// The record of a plan applied at a time, keeping only the files that were written (or
/// skipped), the units written whole in them, and the hole places in them.
///
/// Example: a plan of three files whose second was refused records the first (and any skipped
/// one), and only the holes placed in it.
pub fn record_of(
    plan: &Plan,
    at: DateTime<Utc>,
    kept: &[String],
    units: &UnitsWritten,
) -> GenerationRecord {
    let files = plan
        .files
        .iter()
        .filter(|file| kept.contains(&file.path))
        .map(|file| RecordedFile {
            path: file.path.clone(),
            lines: file.lines,
            status: file.status,
            units: units.get(&file.path).cloned().unwrap_or_default(),
        })
        .collect();
    GenerationRecord {
        version: RECORD_VERSION,
        id: plan.id.clone(),
        at,
        generator: plan.generator.clone(),
        inputs: plan.inputs.clone(),
        files,
        holes: holes_in(&plan.holes, kept),
        fix: plan.fix.as_ref().map(|fix| RecordedFix {
            rule: fix.rule.clone(),
            file: fix.file.clone(),
            line: fix.line,
            fingerprint: fix.fingerprint.clone(),
            index: fix.index,
        }),
        changed: plan
            .files
            .iter()
            .filter(|file| file.status == FileStatus::Changed && kept.contains(&file.path))
            .map(|file| ChangedFile {
                path: file.path.clone(),
                added: file.added,
                removed: file.removed,
                region: file.region.clone(),
            })
            .collect(),
    }
}

/// The units of a planned file that the generation wrote whole, each with its name and
/// fingerprint. In a new file, that is every unit. In a changed file, a unit counts only when
/// its name is new to the file and every line of it that holds a letter or a digit is a line
/// the plan added. A unit the plan only added lines to still holds code someone else wrote, so
/// it is left out, and scry reviews it. A skipped or unchanged file has none.
///
/// `after` are the units of the file's text as planned, `before` those of its text when the
/// plan was made (none for a new file).
///
/// Example: an insert that puts a new function `refund` at the end of `orders.py` and a
/// parameter in the existing `cancel` records `refund` only. A lone `}` the diff matched to an
/// old line does not stop `refund` counting: it says nothing anyone wrote.
pub fn units_written(file: &PlannedFile, after: &[Unit], before: &[Unit]) -> Vec<RecordedUnit> {
    let added = AddedLines::of(file);
    let wholly_written = |unit: &&Unit| match file.status {
        FileStatus::New => true,
        FileStatus::Changed => {
            !before.iter().any(|old| old.name == unit.name) && added.hold_every_worded_line(unit)
        }
        FileStatus::Skipped | FileStatus::Unchanged => false,
    };
    after
        .iter()
        .filter(wholly_written)
        .map(|unit| RecordedUnit {
            name: unit.name.clone(),
            fingerprint: unit.fingerprint,
        })
        .collect()
}

/// A changed file's text as planned, and which of its lines (from 1) the plan added.
struct AddedLines<'a> {
    lines: Vec<&'a str>,
    added: BTreeSet<u32>,
}

impl<'a> AddedLines<'a> {
    fn of(file: &'a PlannedFile) -> AddedLines<'a> {
        AddedLines {
            lines: file.text.lines().collect(),
            added: added_lines(&file.before, &file.text),
        }
    }

    /// Whether each line of the unit that holds a letter or a digit is an added one.
    fn hold_every_worded_line(&self, unit: &Unit) -> bool {
        (unit.span.start..=unit.span.end)
            .filter(|line| {
                self.lines
                    .get((*line as usize).saturating_sub(1))
                    .is_some_and(|text| text.chars().any(char::is_alphanumeric))
            })
            .all(|line| self.added.contains(&line))
    }
}

/// The open hole places a plan leaves in the files written: one row per placeholder place.
pub fn open_holes_of(plan: &Plan, written: &[String]) -> Vec<OpenHole> {
    holes_in(&plan.holes, written)
        .into_iter()
        .filter(|hole| hole.source == HoleOrigin::Placeholder)
        .flat_map(|hole| {
            hole.places
                .iter()
                .map(move |place| OpenHole {
                    generation: plan.id.clone(),
                    generator: plan.generator.clone(),
                    file: place.file.clone(),
                    line: place.line,
                    name: hole.name.clone(),
                    kind: hole.kind.clone(),
                    instruction: hole.instruction.clone(),
                    placeholder: place.text.clone(),
                    edges: place.edges.clone(),
                    frame: place.frame.clone(),
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The holes with only their places in the given files; a hole left with no place is dropped.
fn holes_in(holes: &[Hole], files: &[String]) -> Vec<Hole> {
    holes
        .iter()
        .map(|hole| Hole {
            places: hole
                .places
                .iter()
                .filter(|place| files.contains(&place.file))
                .cloned()
                .collect(),
            ..hole.clone()
        })
        .filter(|hole| !hole.places.is_empty())
        .collect()
}

/// Open holes in the order `spellbook holes` lists them: by file, then line, then name.
pub fn sorted_open_holes(mut holes: Vec<OpenHole>) -> Vec<OpenHole> {
    holes.sort_by(|a, b| (&a.file, a.line, &a.name).cmp(&(&b.file, b.line, &b.name)));
    holes
}

#[cfg(test)]
mod tests {
    use super::*;
    use sorcerer_core::domain::fingerprint::fingerprint;
    use sorcerer_core::domain::unit::{Span, UnitKind};

    fn unit(text: &str, name: &str, start: u32, end: u32) -> Unit {
        let span = Span { start, end };
        Unit {
            name: name.into(),
            kind: UnitKind::Function,
            span,
            body: None,
            fingerprint: fingerprint(text, span),
        }
    }

    fn names(units: &[RecordedUnit]) -> Vec<&str> {
        units.iter().map(|unit| unit.name.as_str()).collect()
    }

    #[test]
    fn a_new_file_records_every_unit_with_its_fingerprint() {
        let text = "unit a {\n  one\n}\nunit b {\n  two\n}\n";
        let file = PlannedFile::new_file("x.txt".into(), text.into());
        let after = [unit(text, "a", 1, 3), unit(text, "b", 4, 6)];
        let written = units_written(&file, &after, &[]);
        assert_eq!(names(&written), ["a", "b"]);
        assert_eq!(written[1].fingerprint, after[1].fingerprint);
    }

    #[test]
    fn a_changed_file_records_only_the_units_it_added_whole() {
        let before = "unit a {\n  one\n}\n";
        let after = "unit a {\n  one\n  extra\n}\nunit b {\n  two\n}\n";
        let file = PlannedFile::changed("x.txt".into(), before.into(), after.into());
        let written = units_written(
            &file,
            &[unit(after, "a", 1, 4), unit(after, "b", 5, 7)],
            &[unit(before, "a", 1, 3)],
        );
        assert_eq!(names(&written), ["b"]);
    }

    #[test]
    fn a_renamed_unit_keeps_the_lines_someone_wrote_and_is_not_recorded() {
        let before = "unit a {\n  one\n}\n";
        let after = "unit c {\n  one\n}\n";
        let file = PlannedFile::changed("x.txt".into(), before.into(), after.into());
        let written = units_written(&file, &[unit(after, "c", 1, 3)], &[unit(before, "a", 1, 3)]);
        assert!(written.is_empty(), "{written:?}");
    }

    #[test]
    fn a_skipped_file_records_none() {
        let file = PlannedFile::left("x.txt".into(), FileStatus::Skipped);
        assert!(units_written(&file, &[unit("u {\n}\n", "u", 1, 2)], &[]).is_empty());
    }

    #[test]
    fn a_record_without_units_still_reads() {
        let line = r#"{"path":"x.txt","lines":3,"status":"new"}"#;
        let file: RecordedFile = serde_json::from_str(line).unwrap();
        assert!(file.units.is_empty());
    }
}
