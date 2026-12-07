//! What spellbook remembers: one record per applied generation (`generations.jsonl`), and the
//! holes still open (`holes.json`).

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sorcerer_core::domain::fingerprint::Fingerprint;
use sorcerer_core::domain::token_fingerprint::TokenFingerprints;
use sorcerer_core::domain::unit::Unit;
use sorcerer_core::domain::versioned::Versioned;

use crate::domain::change::kept_lines;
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
/// (`Order.cancel`), the fingerprint of its text as written, and the fingerprint of its tokens,
/// which a formatter does not change (see core's `TokenFingerprints`). A record written before
/// spellbook kept token fingerprints has none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedUnit {
    pub name: String,
    pub fingerprint: Fingerprint,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<Fingerprint>,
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
    /// The guide the hole names, from the project's root (see `Hole::guide`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guide: Option<String>,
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

/// A file's units as one text of it holds them, each with its token fingerprint.
#[derive(Debug, Clone, Default)]
pub struct UnitsOfText {
    pub units: Vec<Unit>,
    pub tokens: TokenFingerprints,
}

impl UnitsOfText {
    fn recorded(&self, unit: &Unit) -> RecordedUnit {
        RecordedUnit {
            name: unit.name.clone(),
            fingerprint: unit.fingerprint,
            tokens: self.tokens.of(unit),
        }
    }
}

/// The units earlier generations wrote whole, by file, name and fingerprint (of either kind).
/// A unit still exactly as one of these was written is generator text, so an insert that grows
/// it leaves it all generated.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WrittenEarlier {
    places: BTreeSet<(String, String, Fingerprint)>,
}

impl WrittenEarlier {
    /// The units the records name.
    pub fn of(records: &[GenerationRecord]) -> WrittenEarlier {
        let places = records
            .iter()
            .flat_map(|record| &record.files)
            .flat_map(|file| {
                file.units.iter().flat_map(|unit| {
                    std::iter::once(unit.fingerprint)
                        .chain(unit.tokens)
                        .map(|fingerprint| (file.path.clone(), unit.name.clone(), fingerprint))
                })
            })
            .collect();
        WrittenEarlier { places }
    }

    /// Whether this unit of the file, with this token fingerprint, is still as an earlier
    /// generation wrote it.
    fn holds(&self, path: &str, unit: &Unit, tokens: Option<Fingerprint>) -> bool {
        std::iter::once(unit.fingerprint)
            .chain(tokens)
            .any(|fingerprint| {
                self.places
                    .contains(&(path.to_string(), unit.name.clone(), fingerprint))
            })
    }
}

/// The units of a planned file that the generation wrote whole, each with its name and both
/// fingerprints. In a new file, that is every unit. In a changed file, a unit counts in two
/// cases. Either every line of it that holds a letter or a digit is a line the plan added, and
/// it is one of the units the plan added under its name (the file holds more units of that name
/// than before). Or the plan added to a unit that an earlier generation wrote and nobody has
/// edited since: every line of it the plan did not add was in that unit. Any other unit the plan
/// only added lines to still holds code someone else wrote, so it is left out, and scry reviews
/// it; so is a unit the plan did not touch.
/// A skipped or unchanged file has none.
///
/// `after` are the units of the file's text as planned, `before` those of its text when the
/// plan was made (none for a new file), `earlier` the units earlier generations wrote.
///
/// Example: an insert that puts a new function `refund` at the end of `orders.py` and a
/// parameter in the existing `cancel` records `refund`, and records `cancel` too only when an
/// earlier generation wrote it and it is untouched since. A crud that adds four more
/// `impl From<…> for AppError` to a file holding four records the four new ones. A lone `}` the
/// diff matched to an old line does not stop a unit counting: it says nothing anyone wrote.
pub fn units_written(
    file: &PlannedFile,
    after: &UnitsOfText,
    before: &UnitsOfText,
    earlier: &WrittenEarlier,
) -> Vec<RecordedUnit> {
    match file.status {
        FileStatus::New => after
            .units
            .iter()
            .map(|unit| after.recorded(unit))
            .collect(),
        FileStatus::Changed => GrownFile::of(file, before, earlier).units_written_whole(after),
        FileStatus::Skipped | FileStatus::Unchanged => Vec::new(),
    }
}

/// A changed file: its text as planned, where each line the plan kept was before (the others
/// it added), its units before, and the units earlier generations wrote.
struct GrownFile<'a> {
    path: &'a str,
    lines: Vec<&'a str>,
    kept: BTreeMap<u32, u32>,
    before: &'a UnitsOfText,
    earlier: &'a WrittenEarlier,
}

impl<'a> GrownFile<'a> {
    fn of(
        file: &'a PlannedFile,
        before: &'a UnitsOfText,
        earlier: &'a WrittenEarlier,
    ) -> GrownFile<'a> {
        GrownFile {
            path: &file.path,
            lines: file.text.lines().collect(),
            kept: kept_lines(&file.before, &file.text),
            before,
            earlier,
        }
    }

    /// The units of the planned text the generation wrote whole (see [`units_written`]). The
    /// new units of one name are counted in file order, up to how many more of that name the
    /// file holds than before.
    fn units_written_whole(&self, after: &UnitsOfText) -> Vec<RecordedUnit> {
        let mut new_under_name = self.how_many_more_of_each_name(after);
        after
            .units
            .iter()
            .filter(|unit| match self.worded_lines_by_origin(unit) {
                (_, kept) if kept.is_empty() => take_one(&mut new_under_name, &unit.name),
                (0, _) => false,
                (_, kept) => self.grew_a_generated_unit(unit, &kept),
            })
            .map(|unit| after.recorded(unit))
            .collect()
    }

    /// For each name, how many more units of it the planned text holds than the text before.
    fn how_many_more_of_each_name(&self, after: &UnitsOfText) -> BTreeMap<String, usize> {
        let count = |units: &[Unit], name: &str| units.iter().filter(|u| u.name == name).count();
        after
            .units
            .iter()
            .map(|unit| {
                let more = count(&after.units, &unit.name)
                    .saturating_sub(count(&self.before.units, &unit.name));
                (unit.name.clone(), more)
            })
            .collect()
    }

    /// Of the unit's lines that hold a letter or a digit: how many the plan added, and the line
    /// each other one was on before. A lone `}` counts in neither: it says nothing anyone wrote.
    fn worded_lines_by_origin(&self, unit: &Unit) -> (usize, Vec<u32>) {
        let worded: Vec<u32> = (unit.span.start..=unit.span.end)
            .filter(|line| {
                self.lines
                    .get((*line as usize).saturating_sub(1))
                    .is_some_and(|text| text.chars().any(char::is_alphanumeric))
            })
            .collect();
        let kept: Vec<u32> = worded
            .iter()
            .filter_map(|line| self.kept.get(line).copied())
            .collect();
        (worded.len() - kept.len(), kept)
    }

    /// Whether the plan grew a unit an earlier generation wrote and nobody edited since: every
    /// line of the unit the plan kept was in one such unit of the same name before.
    fn grew_a_generated_unit(&self, unit: &Unit, kept_from: &[u32]) -> bool {
        self.before.units.iter().any(|old| {
            old.name == unit.name
                && kept_from.iter().all(|line| old.span.holds(*line))
                && self
                    .earlier
                    .holds(self.path, old, self.before.tokens.of(old))
        })
    }
}

/// Takes one from the name's count, when any is left.
fn take_one(counts: &mut BTreeMap<String, usize>, name: &str) -> bool {
    match counts.get_mut(name) {
        Some(left) if *left > 0 => {
            *left -= 1;
            true
        }
        _ => false,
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
                    guide: hole.guide.clone(),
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

/// The holes to remember after a generation: the saved ones, each moved to where the
/// generation's inserts put its line, but with no row in a file written whole (the new file
/// replaces whatever was remembered at its path) and none at a place the generation records
/// again, then the places the generation left.
///
/// A generation changes an existing file only by inserting, so a placeholder an earlier one left
/// there is still in the file and its row stays, moved down when the insert lands above it. A
/// saved row with the file, name, placeholder and line of a place the generation left is that
/// same place (a generation applied, discarded and applied again), so only the new row is kept.
/// An old row whose hole was filled does not take a new placeholder of the same name on another
/// line: the new row is recorded on it, so the next look gives the line to it (`lines_kept`).
///
/// Example: `handle` is open in `a.txt` at line 5, and a later generation inserts 4 lines above
/// it with another `handle` at line 2: the rows are `handle` at 2 and `handle` at 9, both open
/// until each is filled.
pub fn holes_after_generation(
    saved: Vec<OpenHole>,
    generation: &HolesOfTheGeneration,
) -> Vec<OpenHole> {
    let kept = saved
        .into_iter()
        .map(|hole| generation.lines_moved.applied_to(hole))
        .filter(|hole| !generation.written.contains(&hole.file))
        .filter(|hole| {
            !generation
                .placed
                .iter()
                .any(|new| new.is_the_place_of(hole))
        });
    sorted_open_holes(kept.chain(generation.placed.iter().cloned()).collect())
}

/// What a generation did that the saved holes follow: the files it wrote whole, how the lines
/// of each file it changed moved, and the hole places it left.
pub struct HolesOfTheGeneration {
    pub written: Vec<String>,
    pub lines_moved: LinesMoved,
    pub placed: Vec<OpenHole>,
}

/// For each file a generation changed, the line each kept line of its text before the change
/// is on after it (lines from 1). A line the change replaced, or one past the end of the text
/// before, is not there and does not move.
///
/// The moves come from a diff of the text before and after, not from where the generation's
/// inserts landed, so they are right whenever the inserted text differs from the lines around
/// it. One case they get wrong: the same text inserted directly above an identical block (a
/// generation applied twice with the same inputs at `start of file`). The diff then keeps the
/// old block as the top one, the earlier row stays on the new placeholder's line and is dropped
/// as the same place, and the lower placeholder is not listed until the next generation
/// records it. Below an identical block the diff is right. Moving rows by the inserts' own
/// changes would need the plan to carry them to the apply.
///
/// Example: 4 lines inserted at the top of a file move its line 1 to 5 and its line 5 to 9.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinesMoved(Vec<(String, BTreeMap<u32, u32>)>);

impl LinesMoved {
    /// The moves of the changed files among these.
    pub fn of(files: &[&PlannedFile]) -> LinesMoved {
        LinesMoved(
            files
                .iter()
                .filter(|file| file.status == FileStatus::Changed)
                .map(|file| {
                    let now_from_before = kept_lines(&file.before, &file.text)
                        .into_iter()
                        .map(|(now, before)| (before, now))
                        .collect();
                    (file.path.clone(), now_from_before)
                })
                .collect(),
        )
    }

    /// The hole with its recorded line moved, when its file changed and the line was kept.
    pub fn applied_to(&self, hole: OpenHole) -> OpenHole {
        let moved = self
            .0
            .iter()
            .find(|(path, _)| *path == hole.file)
            .and_then(|(_, lines)| lines.get(&hole.line).copied());
        match moved {
            Some(line) => OpenHole { line, ..hole },
            None => hole,
        }
    }
}

impl OpenHole {
    /// Whether the other row is recorded at this row's place: the same file, name, placeholder
    /// and line.
    fn is_the_place_of(&self, other: &OpenHole) -> bool {
        self.file == other.file
            && self.name == other.name
            && self.placeholder == other.placeholder
            && self.line == other.line
    }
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

    fn saved_hole(file: &str, name: &str, line: u32, generation: &str) -> OpenHole {
        OpenHole {
            generation: generation.into(),
            generator: "g".into(),
            file: file.into(),
            line,
            name: name.into(),
            kind: "text".into(),
            instruction: "x".into(),
            guide: None,
            placeholder: "todo_x".into(),
            edges: String::new(),
            frame: Vec::new(),
        }
    }

    fn generation_placing(placed: Vec<OpenHole>) -> HolesOfTheGeneration {
        HolesOfTheGeneration {
            written: Vec::new(),
            lines_moved: LinesMoved::default(),
            placed,
        }
    }

    #[test]
    fn a_hole_placed_again_at_its_own_place_is_remembered_once() {
        let saved = vec![saved_hole("a.txt", "handle", 5, "first")];
        let placed = vec![saved_hole("a.txt", "handle", 5, "second")];
        let after = holes_after_generation(saved, &generation_placing(placed));
        let generations: Vec<&str> = after.iter().map(|hole| hole.generation.as_str()).collect();
        assert_eq!(generations, ["second"]);
    }

    #[test]
    fn a_hole_placed_again_in_a_changed_file_keeps_the_earlier_one() {
        let saved = vec![
            saved_hole("a.txt", "handle", 5, "first"),
            saved_hole("a.txt", "field", 3, "first"),
            saved_hole("b.txt", "handle", 9, "first"),
        ];
        let placed = vec![saved_hole("a.txt", "handle", 7, "second")];
        let after = holes_after_generation(saved, &generation_placing(placed));
        let rows: Vec<(&str, &str, u32)> = after
            .iter()
            .map(|hole| (hole.file.as_str(), hole.name.as_str(), hole.line))
            .collect();
        assert_eq!(
            rows,
            [
                ("a.txt", "field", 3),
                ("a.txt", "handle", 5),
                ("a.txt", "handle", 7),
                ("b.txt", "handle", 9)
            ]
        );
    }

    fn unit(text: &str, name: &str, start: u32, end: u32) -> Unit {
        let span = Span { start, end };
        Unit {
            name: name.into(),
            kind: UnitKind::Function,
            span,
            definition: span,
            body: None,
            fingerprint: fingerprint(text, span),
        }
    }

    /// Units with no token fingerprints: these tests are about which units count.
    fn units(units: Vec<Unit>) -> UnitsOfText {
        UnitsOfText {
            units,
            tokens: TokenFingerprints::default(),
        }
    }

    fn names(units: &[RecordedUnit]) -> Vec<&str> {
        units.iter().map(|unit| unit.name.as_str()).collect()
    }

    /// The units written whole of a file changed from `before` to `after`.
    fn written_in_change(
        before: &str,
        after: &str,
        units_after: Vec<Unit>,
        units_before: Vec<Unit>,
        earlier: &WrittenEarlier,
    ) -> Vec<RecordedUnit> {
        let file = PlannedFile::changed("x.txt".into(), before.into(), after.into());
        units_written(&file, &units(units_after), &units(units_before), earlier)
    }

    /// An earlier generation's record naming these units of `x.txt`.
    fn earlier_record(written: &[Unit]) -> WrittenEarlier {
        let line = serde_json::json!({
            "version": 1, "id": "a", "at": "2026-11-28T12:00:00Z", "generator": "g",
            "inputs": {}, "holes": [],
            "files": [{"path": "x.txt", "lines": 3, "status": "new", "units": written
                .iter()
                .map(|unit| serde_json::json!({"name": unit.name, "fingerprint": unit.fingerprint}))
                .collect::<Vec<_>>()}],
        });
        WrittenEarlier::of(&[serde_json::from_value(line).unwrap()])
    }

    #[test]
    fn a_new_file_records_every_unit_with_its_fingerprint() {
        let text = "unit a {\n  one\n}\nunit b {\n  two\n}\n";
        let file = PlannedFile::new_file("x.txt".into(), text.into());
        let after = units(vec![unit(text, "a", 1, 3), unit(text, "b", 4, 6)]);
        let written = units_written(
            &file,
            &after,
            &units(Vec::new()),
            &WrittenEarlier::default(),
        );
        assert_eq!(names(&written), ["a", "b"]);
        assert_eq!(written[1].fingerprint, after.units[1].fingerprint);
    }

    #[test]
    fn a_changed_file_records_only_the_units_it_added_whole() {
        let before = "unit a {\n  one\n}\n";
        let after = "unit a {\n  one\n  extra\n}\nunit b {\n  two\n}\n";
        let written = written_in_change(
            before,
            after,
            vec![unit(after, "a", 1, 4), unit(after, "b", 5, 7)],
            vec![unit(before, "a", 1, 3)],
            &WrittenEarlier::default(),
        );
        assert_eq!(names(&written), ["b"]);
    }

    #[test]
    fn more_units_of_a_name_already_there_are_recorded_but_the_old_one_is_not() {
        let before = "impl Error {\n  one\n}\n";
        let after = "impl Error {\n  one\n}\nimpl Error {\n  two\n}\nimpl Error {\n  three\n}\n";
        let written = written_in_change(
            before,
            after,
            vec![
                unit(after, "Error", 1, 3),
                unit(after, "Error", 4, 6),
                unit(after, "Error", 7, 9),
            ],
            vec![unit(before, "Error", 1, 3)],
            &WrittenEarlier::default(),
        );
        let lines: Vec<u32> = written
            .iter()
            .map(|recorded| {
                [4, 7]
                    .into_iter()
                    .find(|start| {
                        unit(after, "Error", *start, start + 2).fingerprint == recorded.fingerprint
                    })
                    .unwrap()
            })
            .collect();
        assert_eq!(lines, [4, 7]);
    }

    #[test]
    fn a_generated_unit_an_insert_grew_is_recorded_again() {
        let before = "unit a {\n  one\n}\n";
        let after = "unit a {\n  one\n  extra\n}\n";
        let old = unit(before, "a", 1, 3);
        let written = written_in_change(
            before,
            after,
            vec![unit(after, "a", 1, 4)],
            vec![old.clone()],
            &earlier_record(&[old]),
        );
        assert_eq!(names(&written), ["a"]);
        assert_eq!(written[0].fingerprint, unit(after, "a", 1, 4).fingerprint);
    }

    #[test]
    fn a_generated_unit_edited_since_and_then_grown_is_not() {
        let written_then = "unit a {\n  one\n}\n";
        let before = "unit a {\n  mine\n}\n";
        let after = "unit a {\n  mine\n  extra\n}\n";
        let written = written_in_change(
            before,
            after,
            vec![unit(after, "a", 1, 4)],
            vec![unit(before, "a", 1, 3)],
            &earlier_record(&[unit(written_then, "a", 1, 3)]),
        );
        assert!(written.is_empty(), "{written:?}");
    }

    #[test]
    fn a_unit_the_plan_did_not_touch_is_not_recorded_again() {
        let before = "unit a {\n  one\n}\n";
        let after = "unit a {\n  one\n}\nunit b {\n  two\n}\n";
        let old = unit(before, "a", 1, 3);
        let written = written_in_change(
            before,
            after,
            vec![unit(after, "a", 1, 3), unit(after, "b", 4, 6)],
            vec![old.clone()],
            &earlier_record(&[old]),
        );
        assert_eq!(names(&written), ["b"]);
    }

    #[test]
    fn a_renamed_unit_keeps_the_lines_someone_wrote_and_is_not_recorded() {
        let before = "unit a {\n  one\n}\n";
        let after = "unit c {\n  one\n}\n";
        let written = written_in_change(
            before,
            after,
            vec![unit(after, "c", 1, 3)],
            vec![unit(before, "a", 1, 3)],
            &WrittenEarlier::default(),
        );
        assert!(written.is_empty(), "{written:?}");
    }

    #[test]
    fn a_skipped_file_records_none() {
        let file = PlannedFile::left("x.txt".into(), FileStatus::Skipped);
        let after = units(vec![unit("u {\n}\n", "u", 1, 2)]);
        assert!(
            units_written(
                &file,
                &after,
                &units(Vec::new()),
                &WrittenEarlier::default()
            )
            .is_empty()
        );
    }

    #[test]
    fn a_record_without_units_or_token_fingerprints_still_reads() {
        let line = r#"{"path":"x.txt","lines":3,"status":"new"}"#;
        let file: RecordedFile = serde_json::from_str(line).unwrap();
        assert!(file.units.is_empty());
        let unit: RecordedUnit =
            serde_json::from_str(r#"{"name":"a","fingerprint":"8fe4240"}"#).unwrap();
        assert_eq!(unit.tokens, None);
    }
}
