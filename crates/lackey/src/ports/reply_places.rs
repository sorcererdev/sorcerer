//! Where a placed reply's text goes: under what was asked, in that file, or in a note opened
//! beside the code. The language server writes both through the editor; tests record.

/// The two places one reply can be written. Each value is made for one reply, so it knows the
/// file and the lines it was asked at, or the note it belongs in.
pub trait ReplyPlaces: Send + Sync {
    /// The reply and its origin line written under what was asked as one undoable edit (as a
    /// comment in the file's language, or a paragraph in prose), with no keypress. Gives back the
    /// text as it went in, so it can be found and taken out again; `None` when it could not land.
    fn write_inline(&self, reply: &str, origin: &str) -> Option<String>;
    /// The reply and its origin line written in a note (a dated one, or the task's) and opened
    /// beside the code with the cursor left where it was. Gives back the note's path relative to
    /// the root, with `/`; `None` when it could not be written.
    fn write_note(&self, reply: &str, origin: &str) -> Option<String>;
}
