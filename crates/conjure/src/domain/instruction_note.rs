//! The `conjure:` note a person leaves for conjure in a file, such as `// conjure: names at
//! most 60 characters`. Once the change is made the note has done its job, so it never stays.

use std::path::{Path, PathBuf};

use sorcerer_core::domain::language::CommentMarks;
use sorcerer_core::domain::unit::Span;

/// What starts a note's words, after the comment mark.
const NOTE_WORD: &str = "conjure:";

/// The notes of one file that sit in a unit or in the comment lines just above it, as the
/// trimmed lines they were written on.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InstructionNotes {
    file: PathBuf,
    lines: Vec<String>,
}

impl InstructionNotes {
    /// The notes in the lines of `unit`, and in the unbroken comment lines right above it, of
    /// `text` (the file `file`). A language with no comments has none.
    ///
    /// Example: with `//`, a unit on lines 4-9 and a line 3 of `// conjure: at most 60`, the
    /// notes are that one line.
    pub fn in_unit(
        file: &Path,
        text: &str,
        unit: Span,
        marks: Option<&CommentMarks>,
    ) -> InstructionNotes {
        let Some(marks) = marks else {
            return InstructionNotes::default();
        };
        let all: Vec<&str> = text.lines().collect();
        let first = first_line_with_comments_above(&all, unit.start, marks);
        let lines = all
            .iter()
            .enumerate()
            .filter(|(index, _)| (first..=unit.end as usize).contains(&(index + 1)))
            .filter(|(_, line)| is_note(line, marks))
            .map(|(_, line)| line.trim().to_string())
            .collect();
        InstructionNotes {
            file: file.to_path_buf(),
            lines,
        }
    }

    /// The note lines, trimmed, in file order: what the person asked.
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// Whether there are no notes.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// The file the notes were found in.
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// The text of `file` with each note's line taken out, as many times as the note stood in
    /// the unit; any other file, and a text that no longer holds the note, stay as they are.
    pub fn removed_from(&self, file: &Path, text: &str) -> String {
        if file != self.file {
            return text.to_string();
        }
        let mut still_to_remove = self.lines.clone();
        text.split_inclusive('\n')
            .filter(
                |line| match still_to_remove.iter().position(|n| n == line.trim()) {
                    Some(at) => {
                        still_to_remove.remove(at);
                        false
                    }
                    None => true,
                },
            )
            .collect()
    }
}

/// The first line (from 1) of the run of comment lines that ends just above `start`; `start`
/// itself when no comment is there.
fn first_line_with_comments_above(lines: &[&str], start: u32, marks: &CommentMarks) -> usize {
    let mut first = start as usize;
    while first > 1
        && lines
            .get(first - 2)
            .is_some_and(|line| marks.inside(line).is_some())
    {
        first -= 1;
    }
    first
}

fn is_note(line: &str, marks: &CommentMarks) -> bool {
    marks
        .inside(line)
        .is_some_and(|words| words.to_lowercase().starts_with(NOTE_WORD))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "x = 1\n# conjure: at most 60\ndef f():\n    # conjure: and trim it\n    pass\n\n# conjure: elsewhere\ndef g():\n    pass\n";

    fn notes() -> InstructionNotes {
        InstructionNotes::in_unit(
            Path::new("a.txt"),
            TEXT,
            Span { start: 3, end: 5 },
            Some(&CommentMarks::line("#")),
        )
    }

    #[test]
    fn the_notes_are_those_in_the_unit_and_in_the_comments_above_it() {
        assert_eq!(
            notes().lines,
            vec!["# conjure: at most 60", "# conjure: and trim it"]
        );
    }

    #[test]
    fn removing_takes_each_note_line_once_and_only_from_its_file() {
        let after = "x = 1\n# conjure: at most 60\ndef f():\n    # conjure: and trim it\n    return 1\n\n# conjure: elsewhere\ndef g():\n    pass\n";
        assert_eq!(
            notes().removed_from(Path::new("a.txt"), after),
            "x = 1\ndef f():\n    return 1\n\n# conjure: elsewhere\ndef g():\n    pass\n"
        );
        assert_eq!(notes().removed_from(Path::new("b.txt"), after), after);
    }

    #[test]
    fn a_language_with_no_comments_has_no_notes() {
        let none = InstructionNotes::in_unit(Path::new("a"), TEXT, Span { start: 1, end: 9 }, None);
        assert_eq!(none.removed_from(Path::new("a"), TEXT), TEXT);
    }
}
