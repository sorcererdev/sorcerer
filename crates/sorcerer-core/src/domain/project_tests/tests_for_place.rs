//! Which tests are for a place in a file, and why: the rules a run "here" and a jump to the
//! tests both follow. The pair of files (`paired_file`) and their tests and units are read
//! first ([`PairRead`]); this file only chooses.
//!
//! For a line, in this order:
//!
//! 1. The line is inside a test: that one test.
//! 2. The line is in a test file, outside any test: the file's tests.
//! 3. The line is in a unit of a code file: the tests in its paired file that call the unit's
//!    own name (the last part of `Workout::add_set`).
//! 4. No test calls it: all the tests of the paired file, said plainly.
//! 5. The line is outside every unit: the paired file's tests.
//! 6. The paired file does not exist: nothing runs, and the answer says where it would be.
//!
//! Tests are never matched to a unit by their names (`test_add_set_…`): that is a naming
//! convention, and the call match covers the cases where it is right.

use std::path::{Path, PathBuf};

use crate::domain::paths::forward_slashes;
use crate::domain::unit::{Unit, unit_at};

use super::test_cases::TestCase;

/// What a file is to its pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Role {
    /// A code file; its tests are in `tests`.
    Code { tests: PathBuf },
    /// A test file; the code it tests is `code`.
    Tests { code: PathBuf },
    /// A file whose tests are in itself (`tests_for` names the file).
    Both,
}

/// A file asked about, its pair, and what was read from them.
#[derive(Debug, Clone)]
pub struct PairRead {
    /// The file asked about, from the project's root.
    pub asked: PathBuf,
    pub role: Role,
    /// Whether the test file is on disk.
    pub tests_exist: bool,
    /// Whether the code file is on disk.
    pub code_exists: bool,
    /// The test file's tests; `None` when the language has no `queries/tests.scm`.
    pub cases: Option<Vec<TestCase>>,
    /// The code file's units (none when it is not on disk).
    pub units: Vec<Unit>,
    /// The language's name, for the sentences.
    pub language: String,
    /// The language's unit separator: `Workout::add_set` is `add_set` to the call match.
    pub unit_separator: String,
}

impl PairRead {
    /// The file that holds the tests.
    pub fn tests_file(&self) -> &Path {
        match &self.role {
            Role::Code { tests } => tests,
            Role::Tests { .. } | Role::Both => &self.asked,
        }
    }

    /// The file the tests are for.
    pub fn code_file(&self) -> &Path {
        match &self.role {
            Role::Tests { code } => code,
            Role::Code { .. } | Role::Both => &self.asked,
        }
    }

    /// Whether the asked file's own lines can be inside a test.
    fn asked_holds_tests(&self) -> bool {
        matches!(self.role, Role::Tests { .. } | Role::Both)
    }

    /// The test the line is inside, in the asked file.
    fn case_at(&self, line: u32) -> Option<&TestCase> {
        if !self.asked_holds_tests() {
            return None;
        }
        self.cases
            .as_deref()?
            .iter()
            .filter(|case| case.span.holds(line))
            .min_by_key(|case| case.span.end - case.span.start)
    }

    /// A unit's own name, without the units around it: `add_set` for `Workout::add_set`.
    fn own_name<'u>(&self, unit: &'u Unit) -> &'u str {
        unit.name
            .rsplit(self.unit_separator.as_str())
            .next()
            .unwrap_or(&unit.name)
    }

    /// The tests that call the unit's own name.
    fn callers_of(&self, unit: &Unit) -> Vec<TestCase> {
        let name = self.own_name(unit);
        self.cases
            .iter()
            .flatten()
            .filter(|case| case.calls.iter().any(|call| call == name))
            .cloned()
            .collect()
    }
}

/// What a run asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    /// The tests for this line (from 1).
    Line(u32),
    /// The file's tests: its own, or its pair's.
    File,
}

/// The tests chosen for a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestsChosen {
    /// The file that holds them.
    pub tests_file: PathBuf,
    /// The file they are for.
    pub code_file: PathBuf,
    pub chosen: Chosen,
    /// Which rule chose them, for the results' header.
    pub why: WhyChosen,
}

/// Some of a file's tests, or all of them (run with the runner's `run_file`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chosen {
    Cases(Vec<TestCase>),
    WholeFile,
}

/// Which rule chose the tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhyChosen {
    /// Rule 1: the line is inside this test.
    TheTestHere { name: String },
    /// Rule 2, 5, or the file asked for: the test file's tests.
    TheFilesTests,
    /// Rule 3: the tests that call the unit.
    CallersOf { unit: String, count: usize },
    /// Rule 4: no test calls the unit, so all of the file's `total` tests run.
    NoCallerOf {
        unit: String,
        own_name: String,
        total: usize,
    },
    /// The language has no `tests.scm`, so the file's tests run.
    NoTestsQuery { language: String },
}

/// Why nothing runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoTests {
    /// Rule 6: the test file is not there yet.
    NotYet { code: PathBuf, would_be: PathBuf },
}

/// The tests for a place, by the rules at the top of this file.
///
/// Example: in `workout.ext`, a line inside `Workout::add_set`, with `workout_test.ext` holding
/// 14 tests of which 2 call `add_set`: those 2, why `CallersOf { unit: "Workout::add_set",
/// count: 2 }`. Had none called it: `WholeFile`, why `NoCallerOf`.
pub fn tests_for_place(pair: &PairRead, asked: Asked) -> Result<TestsChosen, NoTests> {
    if !pair.tests_exist {
        return Err(NoTests::NotYet {
            code: pair.code_file().to_path_buf(),
            would_be: pair.tests_file().to_path_buf(),
        });
    }
    let (chosen, why) = chosen_for(pair, asked);
    Ok(TestsChosen {
        tests_file: pair.tests_file().to_path_buf(),
        code_file: pair.code_file().to_path_buf(),
        chosen,
        why,
    })
}

fn chosen_for(pair: &PairRead, asked: Asked) -> (Chosen, WhyChosen) {
    let whole = |why| (Chosen::WholeFile, why);
    let Asked::Line(line) = asked else {
        return whole(WhyChosen::TheFilesTests);
    };
    if pair.cases.is_none() {
        return whole(WhyChosen::NoTestsQuery {
            language: pair.language.clone(),
        });
    }
    if let Some(case) = pair.case_at(line) {
        let why = WhyChosen::TheTestHere {
            name: case.name.clone(),
        };
        return (Chosen::Cases(vec![case.clone()]), why);
    }
    if matches!(pair.role, Role::Tests { .. }) {
        return whole(WhyChosen::TheFilesTests);
    }
    let Some(unit) = unit_at(&pair.units, line) else {
        return whole(WhyChosen::TheFilesTests);
    };
    let callers = pair.callers_of(unit);
    if callers.is_empty() {
        return whole(WhyChosen::NoCallerOf {
            unit: unit.name.clone(),
            own_name: pair.own_name(unit).to_string(),
            total: pair.cases.as_ref().map_or(0, Vec::len),
        });
    }
    let why = WhyChosen::CallersOf {
        unit: unit.name.clone(),
        count: callers.len(),
    };
    (Chosen::Cases(callers), why)
}

/// A place to jump to: a file from the project's root, a line from 1, and what is there.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct JumpPlace {
    pub path: PathBuf,
    pub line: u32,
    pub label: String,
}

/// Where "go to the tests" (or, from a test, "go to the code") goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Jump {
    /// One place or several, for the person to pick from.
    Places(Vec<JumpPlace>),
    /// The file to go to is not there yet: the editor opens it as a new buffer.
    Missing { path: PathBuf },
}

/// Where to jump from a line (or from the file, with no line), by the same rules as a run:
///
/// - from a test: the unit of the code file that the test calls first, else the code file's
///   first line;
/// - from elsewhere in a test file: the code file's first line;
/// - from a unit of a code file: the tests that call it, else the test file's first line;
/// - from outside every unit: the test file's first line.
///
/// Example: from inside `add_set_appends`, which calls `Workout::new` then `add_set`, in a
/// code file whose units are `Workout`, `Workout::new` and `Workout::add_set`: the line of
/// `Workout::new`, labelled `Workout::new`.
pub fn jump_places(pair: &PairRead, line: Option<u32>) -> Jump {
    let to_code = match line.and_then(|line| pair.case_at(line)) {
        Some(case) => Some(Some(case)),
        None if matches!(pair.role, Role::Tests { .. }) => Some(None),
        None => None,
    };
    match to_code {
        Some(case) => jump_to_code(pair, case),
        None => jump_to_tests(pair, line),
    }
}

/// To the unit the test calls first, else the code file's first line.
fn jump_to_code(pair: &PairRead, case: Option<&TestCase>) -> Jump {
    if !pair.code_exists {
        return Jump::Missing {
            path: pair.code_file().to_path_buf(),
        };
    }
    let called = case.and_then(|case| {
        case.calls
            .iter()
            .find_map(|call| pair.units.iter().find(|unit| pair.own_name(unit) == call))
    });
    let place = match called {
        Some(unit) => JumpPlace {
            path: pair.code_file().to_path_buf(),
            line: unit.definition.start,
            label: unit.name.clone(),
        },
        None => first_line_of(pair.code_file()),
    };
    Jump::Places(vec![place])
}

/// To the tests that call the unit at the line, else the test file's first line.
fn jump_to_tests(pair: &PairRead, line: Option<u32>) -> Jump {
    if !pair.tests_exist {
        return Jump::Missing {
            path: pair.tests_file().to_path_buf(),
        };
    }
    let callers = line
        .and_then(|line| unit_at(&pair.units, line))
        .map(|unit| pair.callers_of(unit))
        .unwrap_or_default();
    if callers.is_empty() {
        return Jump::Places(vec![first_line_of(pair.tests_file())]);
    }
    Jump::Places(
        callers
            .into_iter()
            .map(|case| JumpPlace {
                path: pair.tests_file().to_path_buf(),
                line: case.span.start,
                label: case.name,
            })
            .collect(),
    )
}

fn first_line_of(path: &Path) -> JumpPlace {
    JumpPlace {
        path: path.to_path_buf(),
        line: 1,
        label: file_name(path),
    }
}

/// The file's name without its folder: `workout_test.ext`.
pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| forward_slashes(path))
}

// The choices' text.

/// Which tests were chosen and why, after the test file's name in the results' header:
/// `2 tests for Workout::add_set`, `no test here calls add_set: running all 14`,
/// `add_set_appends`, `the file's tests`.
pub fn why_chosen_text(chosen: &TestsChosen) -> String {
    match &chosen.why {
        WhyChosen::TheTestHere { name } => name.clone(),
        WhyChosen::TheFilesTests => "the file's tests".to_string(),
        WhyChosen::CallersOf { unit, count: 1 } => format!("1 test for {unit}"),
        WhyChosen::CallersOf { unit, count } => format!("{count} tests for {unit}"),
        WhyChosen::NoCallerOf {
            own_name, total, ..
        } => format!("no test here calls {own_name}: running all {total}"),
        WhyChosen::NoTestsQuery { language } => {
            format!("no queries/tests.scm for {language}: running the file's tests")
        }
    }
}

/// `no tests yet for workout.ext: they would be in src/features/workouts/domain/workout_test.ext`.
pub fn no_tests_text(no_tests: &NoTests) -> String {
    match no_tests {
        NoTests::NotYet { code, would_be } => format!(
            "no tests yet for {}: they would be in {}",
            file_name(code),
            forward_slashes(would_be)
        ),
    }
}
