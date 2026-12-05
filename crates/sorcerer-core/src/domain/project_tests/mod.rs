//! A project's tests: which file holds a file's tests, which parts of it are tests, which
//! tests are for a place, the command that runs them, reading what the runner prints, a run's
//! results, and the lines that draw them. Everything here decides; the runner itself is the
//! port `ports/test_runner.rs`, and `adapters/project_tests.rs` reads the files and runs it.
//!
//! - `test_table.rs`: `[test]` in a language file, read strictly.
//! - `paired_file.rs`: a file's test file, and a test file's code file.
//! - `test_cases.rs`: the tests `queries/tests.scm` captures.
//! - `tests_for_place.rs`: the tests for a line or a file, and where a jump goes.
//! - `test_command.rs`: the ids of the tests and the command for a scope.
//! - `output_lines.rs`, `junit_report.rs`: reading the runner's lines, or its report.
//! - `test_run.rs`: a run's results and how it ended; the last run, kept.
//! - `results_view.rs`: a run as drawn lines.

// spellbook:region domain-parts (from crates/sorcerer-core/src/domain/project_tests/*.rs; edit .sorcerer/spellbook/regions.toml, not this block)
pub mod junit_report;
pub mod output_lines;
pub mod paired_file;
pub mod results_view;
pub mod test_cases;
pub mod test_command;
pub mod test_run;
pub mod test_table;
pub mod tests_for_place;
// spellbook:end domain-parts
