//! The units spellbook wrote and nobody has edited since, which a pass leaves out unless asked
//! (`[scry] generated = "review"`, `scry --generated`).
//!
//! spellbook appends one line to `.sorcerer/state/spellbook/generations.jsonl` for each
//! generation it applies, naming every unit it wrote whole with the unit's fingerprint and its
//! token fingerprint. scry reads that file with a reader of its own (products never import each
//! other), so only the fields scry needs are here. A unit counts as generated only while its
//! file, its name and one of its fingerprints are all still the ones recorded. The token
//! fingerprint is the same through anything a formatter does (`cargo fmt` joining or splitting
//! lines, a trailing comma), so formatting generated code keeps it generated; any edit to what
//! the code says changes both, and the unit is reviewed again.
//!
//! The file is local state, never committed: a fresh clone, or CI, has none and reviews
//! everything.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;
use sorcerer_core::domain::fingerprint::Fingerprint;
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::domain::unit::Unit;

/// The record version scry reads; a line of any other version is passed over.
const RECORD_VERSION: u32 = 1;

/// The generation that wrote a unit: its generator and its id, as `spellbook show` names it.
///
/// Example: `{ generator: "crud", id: "e13b85a3" }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Generation {
    pub generator: String,
    pub id: String,
}

/// Every unit the generation records name, by file, unit name and fingerprint (ordinary or
/// token). Empty when there are no records, or when the run reviews generated code.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GeneratedUnits {
    by_place: BTreeMap<(String, String, Fingerprint), Generation>,
}

impl GeneratedUnits {
    /// The units named in the text of `generations.jsonl`. A line that does not read, of
    /// another version, or written before spellbook recorded units, names none.
    ///
    /// Example: a line `{"version": 1, "id": "e13b85a3", "generator": "crud", "files": [{"path":
    /// "src/notes.rs", "units": [{"name": "list_notes", "fingerprint": "8fe4240"}]}], ...}`
    /// names `list_notes` in `src/notes.rs` at `8fe4240`.
    pub fn from_records(text: &str) -> GeneratedUnits {
        let by_place = text
            .lines()
            .filter_map(|line| serde_json::from_str::<RecordLine>(line).ok())
            .filter(|record| record.version == RECORD_VERSION)
            .flat_map(RecordLine::into_places)
            .collect();
        GeneratedUnits { by_place }
    }

    /// The generation that wrote this unit of the file, when the unit is still as written,
    /// formatting aside: same path, same name, and its fingerprint or its token fingerprint
    /// (`tokens`, when known) the one recorded. `None` for any unit someone edited or wrote by
    /// hand.
    pub fn generation_of(
        &self,
        file: &Path,
        unit: &Unit,
        tokens: Option<Fingerprint>,
    ) -> Option<&Generation> {
        std::iter::once(unit.fingerprint)
            .chain(tokens)
            .find_map(|fingerprint| {
                self.by_place
                    .get(&(forward_slashes(file), unit.name.clone(), fingerprint))
            })
    }

    /// Whether any record names a unit of this file: only then is it worth working out its
    /// token fingerprints.
    pub fn names_units_in(&self, file: &Path) -> bool {
        let path = forward_slashes(file);
        self.by_place
            .keys()
            .any(|(recorded, _, _)| *recorded == path)
    }
}

/// One line of `generations.jsonl`, as far as scry reads it.
#[derive(Deserialize)]
struct RecordLine {
    version: u32,
    id: String,
    generator: String,
    files: Vec<FileLine>,
}

#[derive(Deserialize)]
struct FileLine {
    path: String,
    #[serde(default)]
    units: Vec<UnitLine>,
}

#[derive(Deserialize)]
struct UnitLine {
    name: String,
    fingerprint: Fingerprint,
    /// Written since spellbook kept token fingerprints; older lines have none.
    #[serde(default)]
    tokens: Option<Fingerprint>,
}

impl RecordLine {
    /// Each unit the record names, keyed by where it is, once for each of its fingerprints, with
    /// the generation that wrote it.
    fn into_places(self) -> Vec<((String, String, Fingerprint), Generation)> {
        let generation = Generation {
            generator: self.generator,
            id: self.id,
        };
        self.files
            .into_iter()
            .flat_map(|file| {
                let path = file.path;
                file.units.into_iter().flat_map(move |unit| {
                    let path = path.clone();
                    std::iter::once(unit.fingerprint)
                        .chain(unit.tokens)
                        .map(move |fingerprint| (path.clone(), unit.name.clone(), fingerprint))
                })
            })
            .map(|place| (place, generation.clone()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sorcerer_core::domain::unit::{Span, UnitKind};

    fn unit(name: &str, fingerprint: &str) -> Unit {
        Unit {
            name: name.into(),
            kind: UnitKind::Function,
            span: Span { start: 1, end: 2 },
            definition: Span { start: 1, end: 2 },
            body: None,
            fingerprint: Fingerprint::parse(fingerprint).unwrap(),
        }
    }

    const LINE: &str = r#"{"version":1,"id":"e13b85a3","at":"2026-11-28T12:00:00Z","generator":"crud","inputs":{},"files":[{"path":"src/notes.x","lines":9,"status":"new","units":[{"name":"list","fingerprint":"8fe4240"}]}],"holes":[]}"#;

    #[test]
    fn a_unit_as_written_is_generated() {
        let generated = GeneratedUnits::from_records(LINE);
        let generation = generated
            .generation_of(Path::new("src/notes.x"), &unit("list", "8fe4240"), None)
            .unwrap();
        assert_eq!(
            (generation.generator.as_str(), generation.id.as_str()),
            ("crud", "e13b85a3")
        );
    }

    #[test]
    fn another_fingerprint_name_or_file_is_not() {
        let generated = GeneratedUnits::from_records(LINE);
        assert!(
            generated
                .generation_of(Path::new("src/notes.x"), &unit("list", "8fe4241"), None)
                .is_none()
        );
        assert!(
            generated
                .generation_of(Path::new("src/notes.x"), &unit("show", "8fe4240"), None)
                .is_none()
        );
        assert!(
            generated
                .generation_of(Path::new("src/other.x"), &unit("list", "8fe4240"), None)
                .is_none()
        );
    }

    #[test]
    fn a_unit_reformatted_since_is_generated_by_its_token_fingerprint() {
        let line = LINE.replace(
            r#""fingerprint":"8fe4240"}"#,
            r#""fingerprint":"8fe4240","tokens":"1234567"}"#,
        );
        let generated = GeneratedUnits::from_records(&line);
        let reformatted = unit("list", "abcdef0");
        let file = Path::new("src/notes.x");
        assert!(generated.generation_of(file, &reformatted, None).is_none());
        assert!(
            generated
                .generation_of(file, &reformatted, Fingerprint::parse("1234567"))
                .is_some()
        );
        assert!(
            generated
                .generation_of(file, &reformatted, Fingerprint::parse("7654321"))
                .is_none()
        );
        assert!(generated.names_units_in(file));
        assert!(!generated.names_units_in(Path::new("src/other.x")));
    }

    #[test]
    fn an_old_record_another_version_or_a_bad_line_names_nothing() {
        let old = r#"{"version":1,"id":"a","generator":"g","files":[{"path":"src/notes.x","lines":9,"status":"new"}]}"#;
        let newer = LINE.replace("\"version\":1", "\"version\":2");
        let bad = LINE.replace("8fe4240", "NOTHEX!");
        let generated = GeneratedUnits::from_records(&format!("{old}\n{newer}\n{bad}\nnot json\n"));
        assert_eq!(generated, GeneratedUnits::default());
    }
}
