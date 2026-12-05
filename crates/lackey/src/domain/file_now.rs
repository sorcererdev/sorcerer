//! A file as a medium finds it before writing: absent, its text, or there but not readable as
//! text. The last two must never be confused with the first: a write over "no such file" is a
//! new file, journaled as created, and undo deletes it.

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
}
