//! The command a run starts, and the ids its tests have: `[test] test_id`, `file_id` and the
//! `run_tests`, `run_file` and `run_all` commands, filled for the tests chosen.
//!
//! The slots `test_id` and `file_id` may use:
//!
//! | slot | what it is |
//! |---|---|
//! | `{= file =}` | the test file, from the project's root: `src/a/b_test.ext` |
//! | `{= dir =}`, `{= stem =}` | its folder, and its name without the extension |
//! | `{= name =}` | the test's name (`test_id` only) |
//! | `{= groups =}` | the names of the groups around it, joined by the language's unit separator (`test_id` only) |
//! | `{= module =}` | the name the code imports the test file by, from `[imports] resolve` read backwards |
//! | `{= code_module =}` | the same for the file the tests are for |
//!
//! In a command, an argument that is exactly `{= ids =}` becomes one argument per chosen test
//! (in `run_tests`), and `{= file_id =}` is the test file's id (in `run_tests` and `run_file`).

use std::path::Path;

use crate::domain::imports_table::ImportsTable;
use crate::domain::language::Language;
use crate::domain::paths::forward_slashes;
use crate::domain::templates::fill;

use super::test_cases::TestCase;
use super::test_table::TestTable;
use super::tests_for_place::{Chosen, TestsChosen};

/// What a run covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunScope {
    /// Tests chosen for a place, or a file's.
    Chosen(TestsChosen),
    /// Every test of the project (or of the folder the runner runs in).
    All,
    /// Tests by the ids the runner reported them with (the failures of the last run), with
    /// what is known of them.
    Again {
        ids: Vec<String>,
        expected: Vec<ExpectedTest>,
    },
}

/// A test the run is expected to report, with the id the runner calls it by: how a name the
/// runner prints finds its place.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExpectedTest {
    pub id: String,
    /// The test file, from the project's root, with `/`.
    pub file: String,
    pub case: TestCase,
}

/// The command for a run, and the tests it is expected to report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestCommand {
    /// The program and its arguments, no shell.
    pub args: Vec<String>,
    /// The tests whose ids are known: the chosen ones, or every test of the file run.
    pub expected: Vec<ExpectedTest>,
}

/// Why a run cannot be made: a key it needs is missing, or a template does not fill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandStop {
    MissingKey {
        language: String,
        key: &'static str,
    },
    BadTemplate {
        language: String,
        key: &'static str,
        why: String,
    },
    /// A test id or a file id that would reach the runner as an option (it starts with `-`):
    /// a test's name and a file's id are the project's text, and neither may become a flag.
    OptionLikeId {
        id: String,
    },
}

/// The tables a command is made from.
pub struct CommandTables<'a> {
    pub language: &'a Language,
    pub test: &'a TestTable,
    pub imports: &'a ImportsTable,
    /// The folder the runner runs in, from the project's root with `/` (empty: the root). The
    /// module slots name a file from there, so a workspace's crate `crates/app` names
    /// `crates/app/src/a.ext` as its `src/a.ext` does.
    pub run_dir: &'a str,
}

/// The command for the scope, and the tests it is expected to report. `cases_of_file` are
/// every test of the test file (to know each one's id when the whole file runs).
///
/// Example: two tests chosen in `src/a/b_test.ext`, with `test_id = "{= code_module =}::tests::
/// {= name =}"` and `run_tests = ["runner", "--exact", "{= ids =}"]`, give
/// `runner --exact a::b::tests::one a::b::tests::two`.
pub fn test_command(
    tables: &CommandTables,
    scope: &RunScope,
    cases_of_file: &[TestCase],
) -> Result<TestCommand, CommandStop> {
    let chosen = match scope {
        RunScope::Chosen(chosen) => chosen,
        RunScope::All => {
            let args = tables.filled_command("run_all", tables.test.run_all.as_ref(), &[], &[])?;
            return Ok(TestCommand {
                args,
                expected: Vec::new(),
            });
        }
        RunScope::Again { ids, expected } => {
            let run_tests = tables.test.run_tests.as_ref();
            let args = tables.filled_command("run_tests", run_tests, &[], ids)?;
            return Ok(TestCommand {
                args,
                expected: expected.clone(),
            });
        }
    };
    let slots = FileSlots::of(tables, chosen);
    let expected_cases = match &chosen.chosen {
        Chosen::Cases(cases) => cases.as_slice(),
        Chosen::WholeFile => cases_of_file,
    };
    let expected = expected_cases
        .iter()
        .map(|case| tables.expected(&slots, case))
        .collect::<Result<Vec<_>, _>>()?;
    let file_id = tables.file_id(&slots)?;
    if file_id.starts_with('-') {
        return Err(CommandStop::OptionLikeId { id: file_id });
    }
    let file_values = [("file_id", file_id.as_str())];
    let args = match &chosen.chosen {
        Chosen::Cases(_) => {
            let ids: Vec<String> = expected.iter().map(|test| test.id.clone()).collect();
            tables.filled_command(
                "run_tests",
                tables.test.run_tests.as_ref(),
                &file_values,
                &ids,
            )?
        }
        Chosen::WholeFile => {
            tables.filled_command("run_file", tables.test.run_file.as_ref(), &file_values, &[])?
        }
    };
    Ok(TestCommand { args, expected })
}

/// The slots every id of one test file shares.
struct FileSlots {
    file: String,
    dir: String,
    stem: String,
    module: Option<String>,
    code_module: Option<String>,
}

impl FileSlots {
    fn of(tables: &CommandTables, chosen: &TestsChosen) -> FileSlots {
        let file = forward_slashes(&chosen.tests_file);
        let module_of = |path: &Path| {
            let file = forward_slashes(path);
            let from_run_dir = match tables.run_dir {
                "" => file.as_str(),
                dir => file
                    .strip_prefix(dir)
                    .and_then(|rest| rest.strip_prefix('/'))
                    .unwrap_or(&file),
            };
            tables.imports.import_name_of(tables.language, from_run_dir)
        };
        FileSlots {
            dir: chosen
                .tests_file
                .parent()
                .map(forward_slashes)
                .unwrap_or_default(),
            stem: chosen
                .tests_file
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default(),
            module: module_of(&chosen.tests_file),
            code_module: module_of(&chosen.code_file),
            file,
        }
    }

    /// Each slot with a value, `extra` ones added.
    fn values<'a>(&'a self, extra: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
        let known = [
            Some(("file", self.file.as_str())),
            Some(("dir", self.dir.as_str())),
            Some(("stem", self.stem.as_str())),
            self.module.as_deref().map(|module| ("module", module)),
            self.code_module
                .as_deref()
                .map(|module| ("code_module", module)),
        ];
        known
            .into_iter()
            .flatten()
            .chain(extra.iter().copied())
            .collect()
    }
}

impl CommandTables<'_> {
    /// The test's id from `test_id`.
    fn expected(&self, slots: &FileSlots, case: &TestCase) -> Result<ExpectedTest, CommandStop> {
        let template = self.required("test_id", self.test.test_id.as_ref())?;
        let groups = case.groups.join(&self.language.unit_separator);
        let values = slots.values(&[("name", &case.name), ("groups", &groups)]);
        Ok(ExpectedTest {
            id: self.filled("test_id", template, &values, slots)?,
            file: slots.file.clone(),
            case: case.clone(),
        })
    }

    /// The test file's id from `file_id`.
    fn file_id(&self, slots: &FileSlots) -> Result<String, CommandStop> {
        let template = self.required("file_id", self.test.file_id.as_ref())?;
        self.filled("file_id", template, &slots.values(&[]), slots)
    }

    /// One template filled; a module slot with no value says which file has no import name.
    fn filled(
        &self,
        key: &'static str,
        template: &str,
        values: &[(&str, &str)],
        slots: &FileSlots,
    ) -> Result<String, CommandStop> {
        fill(template, values).map_err(|why| {
            let why = match (
                template.contains("module"),
                &slots.module,
                &slots.code_module,
            ) {
                (true, None, _) | (true, _, None) => no_import_name_text(&slots.file, &why),
                _ => why,
            };
            self.bad_template(key, why)
        })
    }

    /// A command with each argument filled, and `{= ids =}` made one argument per id.
    fn filled_command(
        &self,
        key: &'static str,
        command: Option<&Vec<String>>,
        values: &[(&str, &str)],
        ids: &[String],
    ) -> Result<Vec<String>, CommandStop> {
        let command = self.required(key, command)?;
        if command.is_empty() {
            return Err(self.bad_template(key, "the command is empty".into()));
        }
        command.iter().try_fold(Vec::new(), |mut args, arg| {
            match is_ids_slot(arg) {
                true => {
                    if let Some(id) = ids.iter().find(|id| id.starts_with('-')) {
                        return Err(CommandStop::OptionLikeId { id: id.clone() });
                    }
                    args.extend(ids.iter().cloned())
                }
                false => args.push(fill(arg, values).map_err(|why| self.bad_template(key, why))?),
            }
            Ok(args)
        })
    }

    fn required<'v, T>(
        &self,
        key: &'static str,
        value: Option<&'v T>,
    ) -> Result<&'v T, CommandStop> {
        value.ok_or_else(|| CommandStop::MissingKey {
            language: self.language.name.clone(),
            key,
        })
    }

    fn bad_template(&self, key: &'static str, why: String) -> CommandStop {
        CommandStop::BadTemplate {
            language: self.language.name.clone(),
            key,
            why,
        }
    }
}

/// Whether the argument is the `{= ids =}` slot alone (spaces inside the braces optional).
fn is_ids_slot(arg: &str) -> bool {
    arg.trim()
        .strip_prefix("{=")
        .and_then(|rest| rest.strip_suffix("=}"))
        .is_some_and(|inside| inside.trim() == "ids")
}

// The commands' text.

/// `[test] run_file is missing for lang: add it to .sorcerer/languages/lang/language.toml`.
pub fn command_stop_text(stop: &CommandStop) -> String {
    match stop {
        CommandStop::MissingKey { language, key } => format!(
            "[test] {key} is missing for {language}: add it to \
             .sorcerer/languages/{language}/language.toml"
        ),
        CommandStop::BadTemplate { language, key, why } => {
            format!("[test] {key} for {language}: {why}")
        }
        CommandStop::OptionLikeId { id } => {
            format!(
                "the test id `{id}` starts with -, so the runner would read it as an option: nothing runs"
            )
        }
    }
}

/// Why a module slot has no value.
fn no_import_name_text(file: &str, why: &str) -> String {
    format!("{why}; {file} or the file it tests matches no [imports] resolve template")
}
