//! Ordering the related files a step is shown: whole files, the closest first. Every one is
//! sent and none is cut; a step too large for the model is refused by it and the change stops with its message.

use crate::domain::situation::RelatedFile;

/// How close a related file is to the step, closest first: a closer file is kept before a
/// farther one when they do not all fit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Closeness {
    /// A file the cursor's file imports, and whose names the unit under the cursor uses.
    UsedByTheUnit,
    /// A file the cursor's file imports.
    Imported,
    /// A file beside an import, in its folder, using its names (a port's adapter).
    BesideAnImport,
    /// The file one folder up from an import that declares its folder (`ports/mod.rs`).
    DeclaringAnImport,
}

/// The related files closest first (a stable order: files equally close keep the order they
/// were found in), each import whose names `unit_text` uses moved up to `UsedByTheUnit`.
///
/// Example: a command importing `Booking` and `Clock` whose `handle` calls `self.clock.now()`
/// puts the `Clock` port first, then `Booking`, then the files beside them.
pub fn closest_first(files: Vec<RelatedFile>, unit_text: &str) -> Vec<RelatedFile> {
    let mut files: Vec<RelatedFile> = files
        .into_iter()
        .map(|file| {
            let used = file.closeness == Closeness::Imported
                && file.names.iter().any(|name| mentions_word(unit_text, name));
            if used {
                RelatedFile {
                    closeness: Closeness::UsedByTheUnit,
                    ..file
                }
            } else {
                file
            }
        })
        .collect();
    files.sort_by_key(|file| file.closeness);
    files
}

/// Whether `word` appears in `text` as a whole word: not inside a longer name.
///
/// Example: `Clock` is in `impl Clock for InMemoryClock`, but not in `ClockFace` or `clock`.
pub fn mentions_word(text: &str, word: &str) -> bool {
    let is_name_char = |c: char| c.is_alphanumeric() || c == '_';
    !word.is_empty()
        && text.match_indices(word).any(|(at, _)| {
            let before = text[..at].chars().next_back();
            let after = text[at + word.len()..].chars().next();
            !before.is_some_and(is_name_char) && !after.is_some_and(is_name_char)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn related(path: &str, chars: usize, closeness: Closeness, names: &[&str]) -> RelatedFile {
        RelatedFile {
            path: path.into(),
            text: "x".repeat(chars),
            closeness,
            names: names.iter().map(|n| n.to_string()).collect(),
        }
    }

    #[test]
    fn a_large_file_is_kept_whole_in_the_order_given() {
        let files = vec![
            related("a", 100_000, Closeness::Imported, &[]),
            related("b", 10, Closeness::Imported, &[]),
        ];
        let ordered = closest_first(files, "");
        assert_eq!(ordered.len(), 2);
        assert_eq!(ordered[0].text.len(), 100_000);
    }

    #[test]
    fn an_import_the_unit_uses_comes_first_then_imports_then_files_near_them() {
        let files = vec![
            related("ports/declarations", 1, Closeness::DeclaringAnImport, &[]),
            related("booking", 1, Closeness::Imported, &["Booking"]),
            related("clock/in_memory", 1, Closeness::BesideAnImport, &[]),
            related("clock/port", 1, Closeness::Imported, &["Clock"]),
        ];
        let order: Vec<_> = closest_first(files, "fn handle(&self, clock: &dyn Clock) {}")
            .into_iter()
            .map(|f| f.path.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            order,
            [
                "clock/port",
                "booking",
                "clock/in_memory",
                "ports/declarations"
            ]
        );
    }

    #[test]
    fn a_word_counts_only_whole() {
        assert!(mentions_word("impl Clock for InMemoryClock", "Clock"));
        assert!(!mentions_word("struct ClockFace; let clock = 1;", "Clock"));
        assert!(!mentions_word("anything", ""));
    }
}
