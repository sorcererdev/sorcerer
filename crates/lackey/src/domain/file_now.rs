//! A file as a medium finds it before writing: absent, its text, or there but not readable as
//! text. The last two must never be confused with the first: a write over "no such file" is a
//! new file, journaled as created, and undo deletes it.

use crate::domain::seen_files::TextKey;

/// A file as it is now: in the person's editor when it holds the file, else on the disk.
///
/// Example: a Latin-1 file on the disk is `Unreadable("stream did not contain valid UTF-8")`,
/// not `Absent`, so lackey never writes over it as if it were new.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileNow {
    /// There is no such file: a write makes it.
    Absent,
    Text(String),
    /// The file is there but is not UTF-8 text, or could not be read; why, in a few words.
    Unreadable(String),
}

impl FileNow {
    /// The file's text, when it has one.
    pub fn text(&self) -> Option<&str> {
        match self {
            FileNow::Text(text) => Some(text),
            FileNow::Absent | FileNow::Unreadable(_) => None,
        }
    }

    /// How the file, as it is now, differs from the file a medium decided to write over
    /// (`expected`): `None` when it may land. Texts are compared as `TextKey` does, so an
    /// editor's own line endings or final newline are no difference. A file that cannot be read
    /// as text always differs.
    ///
    /// Example: now `Text("b")`, expected `Text("a")` is `Changed("b")`; now `Text("a\r\n")`,
    /// expected `Text("a")` is `None`.
    pub fn differs_from(&self, expected: &FileNow) -> Option<Difference> {
        match (self, expected) {
            (FileNow::Unreadable(why), _) => Some(Difference::NotText(why.clone())),
            (FileNow::Text(now), FileNow::Text(was)) if TextKey::of(now) == TextKey::of(was) => {
                None
            }
            (FileNow::Absent, FileNow::Absent) => None,
            (FileNow::Text(now), _) => Some(Difference::Changed(now.clone())),
            (FileNow::Absent, _) => Some(Difference::Gone),
        }
    }
}

/// How a file differs from the one a medium decided to write over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Difference {
    /// It holds another text now: this one.
    Changed(String),
    /// It was deleted since.
    Gone,
    /// It cannot be read as text; why.
    NotText(String),
}
