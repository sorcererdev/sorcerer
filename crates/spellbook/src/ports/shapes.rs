//! The shape of a file's types, read through its language's queries. Behind a port so the use
//! cases do not touch a parser.

use std::path::Path;

use sorcerer_core::Result;

use crate::domain::file_shape::FileShape;

pub trait Shapes: Send + Sync {
    /// The types the file (by its path relative to the root) defines at its top level, read from
    /// the given text, which may be an editor's unsaved buffer. `None` when no language covers
    /// the file, or its language has no shape captures (`queries/shapes.scm`) or no `[shape]`
    /// table.
    ///
    /// Example: a file holding `pub struct Workout { id: WorkoutId }` gives one type, `Workout`,
    /// with one field `id`; a Markdown file gives `None`.
    fn read(&self, file: &Path, text: &str) -> Result<Option<FileShape>>;
}
