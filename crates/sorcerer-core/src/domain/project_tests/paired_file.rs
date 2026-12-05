//! Which file holds a file's tests, and which file a test file tests: `[test] tests_for` (and
//! `dir_replace`) read forwards, and the same template read backwards, its `{= dir =}` and
//! `{= stem =}` matched as the pattern's two captures.
//!
//! A template that is the file itself (`"{= dir =}/{= stem =}.ext"`, tests in the same file)
//! is allowed: the file is then its own pair.

use std::path::{Path, PathBuf};

use crate::domain::language::Language;
use crate::domain::paths::forward_slashes;
use crate::domain::templates::{Piece, fill, pieces};
use crate::{Error, Result};

use super::test_table::{TestTable, test_table};

/// Where the tests of a file would be, from the language's `[test] tests_for` (and
/// `dir_replace`); `None` when the language names no place.
///
/// Example: `src/a/b.ext` with `"{= dir =}/{= stem =}_test.ext"` is `src/a/b_test.ext`; with
/// `dir_replace = ["src/main/", "src/test/"]` and `"{= dir =}/{= stem =}Test.ext"`,
/// `src/main/a/B.ext` is `src/test/a/BTest.ext`.
pub fn tests_path(lang: &Language, file: &Path) -> Result<Option<PathBuf>> {
    let table = test_table(lang)?;
    tests_path_in(&table, lang, file)
}

/// [`tests_path`] with the table already read.
pub fn tests_path_in(table: &TestTable, lang: &Language, file: &Path) -> Result<Option<PathBuf>> {
    let Some(template) = &table.tests_for else {
        return Ok(None);
    };
    let folder = file.parent().map(forward_slashes).unwrap_or_default();
    let Some(dir) = replaced_folder(&folder, table.dir_replace.as_ref(), Direction::ToTests) else {
        return Ok(None);
    };
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let filled =
        fill(template, &[("dir", &dir), ("stem", &stem)]).map_err(|why| Error::Language {
            name: lang.name.clone(),
            why: format!("[test] tests_for: {why}"),
        })?;
    Ok(Some(PathBuf::from(filled.trim_start_matches('/'))))
}

/// The code file a test file tests: `tests_for` read backwards. The code file is taken to
/// have the test file's extension, and is only the answer when reading `tests_for` forwards
/// from it gives the test file back. `None` when the file is no test file of this language
/// (it does not match the template), or the template cannot be read backwards (it uses a
/// filter, or a value other than `dir` and `stem`).
///
/// Examples: with `"{= dir =}/{= stem =}_test.ext"`, `src/a/b_test.ext` is `src/a/b.ext`, and
/// `src/a/b.ext` is `None`. With `"{= dir =}/{= stem =}.ext"` (tests in the same file),
/// `src/a/b.ext` is `src/a/b.ext`.
pub fn code_path_of(table: &TestTable, lang: &Language, test_file: &Path) -> Option<PathBuf> {
    let template = table.tests_for.as_ref()?;
    let wanted = forward_slashes(test_file);
    let (dir, stem) = dir_and_stem_in(template, &wanted)?;
    let code_dir = replaced_folder(&dir, table.dir_replace.as_ref(), Direction::ToCode)?;
    let extension = test_file
        .extension()
        .map(|x| format!(".{}", x.to_string_lossy()))
        .unwrap_or_default();
    let code = PathBuf::from(format!("{code_dir}/{stem}{extension}").trim_start_matches('/'));
    let forwards = tests_path_in(table, lang, &code).ok()??;
    (forward_slashes(&forwards) == wanted).then_some(code)
}

/// Which way a folder is moved by `dir_replace`.
#[derive(Clone, Copy)]
enum Direction {
    ToTests,
    ToCode,
}

/// The folder with `dir_replace`'s first `from` made `to` (going to the tests), or its first
/// `to` made `from` (coming back to the code); the folder itself when there is no
/// `dir_replace`; `None` when the folder holds no such part.
fn replaced_folder(
    folder: &str,
    dir_replace: Option<&[String; 2]>,
    direction: Direction,
) -> Option<String> {
    let Some([from, to]) = dir_replace else {
        return Some(folder.to_string());
    };
    let (out, into) = match direction {
        Direction::ToTests => (from, to),
        Direction::ToCode => (to, from),
    };
    let with_slash = format!("{folder}/");
    with_slash
        .contains(out.as_str())
        .then(|| with_slash.replacen(out.as_str(), into, 1))
        .map(|replaced| replaced.trim_end_matches('/').to_string())
}

/// The `{= dir =}` and `{= stem =}` a path was filled with, when it matches the template.
/// `dir` may hold `/`, `stem` may not, and the text between them must match exactly. A path
/// whose `{= dir =}` was empty lost its leading `/` when it was filled, so it is tried with one
/// put back.
///
/// Example: `{= dir =}/{= stem =}_test.ext` over `src/a/b_test.ext` is `("src/a", "b")`, and
/// over `b_test.ext` is `("", "b")`.
fn dir_and_stem_in(template: &str, path: &str) -> Option<(String, String)> {
    let pattern = template_as_pattern(template)?;
    [path.to_string(), format!("/{path}")]
        .iter()
        .find_map(|tried| {
            let captures = pattern.captures(tried)?;
            let value = |name: &str| captures.name(name).map_or("", |m| m.as_str()).to_string();
            Some((value("dir"), value("stem")))
        })
}

/// The template as a regular expression: its text matched exactly, `{= dir =}` as any
/// folder, `{= stem =}` as one file name. `None` for a template with a filter or another
/// value, which cannot be read backwards.
fn template_as_pattern(template: &str) -> Option<regex::Regex> {
    let body: Option<String> = pieces(template)
        .ok()?
        .into_iter()
        .map(|piece| match piece {
            Piece::Text(text) => Some(regex::escape(text)),
            Piece::Value {
                name: "dir",
                filters,
            } if filters.is_empty() => Some("(?P<dir>.*)".into()),
            Piece::Value {
                name: "stem",
                filters,
            } if filters.is_empty() => Some("(?P<stem>[^/]+)".into()),
            _ => None,
        })
        .collect();
    regex::Regex::new(&format!("^{}$", body?)).ok()
}
