//! Where notes live: `.sorcerer/notes/`, the one directory under `.sorcerer/` that the fences
//! leave open (`sorcerer_core::domain::fences::NOTES_DIR`). A note is an ordinary file there:
//! the person can write in it, and lackey triages it, answers it on save and takes
//! *do this* from it like any other file.
//!
//! Two kinds are written, each named so that a later one never takes its place: a task's note
//! (`t3-why-is-it-slow.md`), which every reply of the task that Jev sends to a buffer is added
//! to, and a reply note, dated and named after the question
//! (`2026-12-03-where-is-total-called.md`, `-2` when that name is taken). A new kind is one more
//! method naming its file the same way.

use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use sorcerer_core::adapters::platform::paths::canonical;
use sorcerer_core::domain::fences::NOTES_DIR;
use sorcerer_core::domain::project::Project;
use sorcerer_core::{Error, Result};

use crate::domain::log_text::title_of;
use crate::domain::task::TaskRecord;

/// A project's notes directory.
#[derive(Debug, Clone)]
pub struct NotesDir {
    root: PathBuf,
    dir: PathBuf,
}

/// What moving the notes from their old place did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NotesMoved {
    pub moved: usize,
    /// Notes left in the old place because a note of the same name is already in the new one.
    pub left: Vec<PathBuf>,
}

impl NotesDir {
    /// The notes directory of the project (not made until a note is written).
    pub fn for_project(project: &Project) -> NotesDir {
        NotesDir::under(&project.root)
    }

    /// The notes directory under a project root.
    pub fn under(root: &Path) -> NotesDir {
        NotesDir {
            root: root.to_path_buf(),
            dir: root.join(NOTES_DIR),
        }
    }

    /// The directory itself.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// A task's note: `<task>-<title as words>.md`, headed by the title.
    ///
    /// Example: task `t3`, title `Why is it slow?` writes `.sorcerer/notes/t3-why-is-it-slow.md`.
    pub fn write_task_note(&self, task: &str, title: &str, text: &str) -> Result<PathBuf> {
        self.write(&format!("{task}-{}.md", slug_of(title)), title, text)
    }

    /// A reply placed in a note of its own: `<day>-<question as words>.md`, headed by the
    /// question; a name already taken gets `-2`, then `-3`, so a second answer to the same
    /// question never hides behind the first.
    ///
    /// Example: on 2026-12-03, `Where is total called?` writes
    /// `.sorcerer/notes/2026-12-03-where-is-total-called.md`, and the next one `…-called-2.md`.
    pub fn write_reply(&self, day: NaiveDate, title: &str, text: &str) -> Result<PathBuf> {
        self.ready()?;
        let base = format!("{day}-{}", slug_of(title));
        (1..)
            .map(|n| match n {
                1 => self.dir.join(format!("{base}.md")),
                n => self.dir.join(format!("{base}-{n}.md")),
            })
            .find_map(|path| match created(&path, title, text) {
                Err(e) if e.kind() == ErrorKind::AlreadyExists => None,
                written => Some(
                    written
                        .map(|()| path.clone())
                        .map_err(|e| Error::io(&path, e)),
                ),
            })
            .expect("some numbered name is free")
    }

    /// A reply of a task's, added to the end of the task's note (written first when missing),
    /// so the note becomes the task's discussion.
    ///
    /// Example: two reports of task `t3` titled `Rename Order` leave `# Rename Order`, the
    /// first report, a blank line and the second.
    pub fn add_to_task_note(&self, task: &str, title: &str, text: &str) -> Result<PathBuf> {
        self.ready()?;
        let path = self.dir.join(format!("{task}-{}.md", slug_of(title)));
        if !std::fs::symlink_metadata(&path).is_ok_and(|kind| kind.is_file()) {
            return self.write_task_note(task, title, text);
        }
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .and_then(|mut file| write!(file, "\n{text}\n"))
            .map_err(|e| Error::io(&path, e))?;
        Ok(path)
    }

    /// A task's reply added to the task's note, which is named and headed by the task's title;
    /// a reply with a title of its own (a `note`) is under that title as a heading.
    ///
    /// Example: task `t3` (`Rename Order to Purchase.`) and the note `Tables` with `Kept.`
    /// leave `t3-rename-order-to-purchase.md` holding `# rename Order to Purchase`, then
    /// `## Tables` and `Kept.`.
    pub fn add_task_reply(&self, task: &TaskRecord, title: &str, text: &str) -> Result<PathBuf> {
        let entry = task_note_entry(task, title, text);
        self.add_to_task_note(&task.id, &title_of(&task.instruction), &entry)
    }

    /// Where a task's note is, written or not: `<task>-<the task's title as words>.md`.
    pub fn task_note_path(&self, task: &TaskRecord) -> PathBuf {
        let title = title_of(&task.instruction);
        self.dir.join(format!("{}-{}.md", task.id, slug_of(&title)))
    }

    /// The directory made, and refused when it leads out of the project.
    fn ready(&self) -> Result<()> {
        std::fs::create_dir_all(&self.dir).map_err(|e| Error::io(&self.dir, e))?;
        self.refuse_a_borrowed_directory()
    }

    /// Writes `# <title>`, a blank line and the text to the note `name` when it is missing; a
    /// note already there is left exactly as it is (the person may have written in it, and a
    /// newer answer never replaces it). A link that stands where the note goes is replaced,
    /// never written through. The directory must be the
    /// project's own (`.sorcerer/` and `.sorcerer/notes/` not links out of it or into
    /// sorcerer's state), else nothing is written.
    fn write(&self, name: &str, title: &str, text: &str) -> Result<PathBuf> {
        self.ready()?;
        let path = self.dir.join(name);
        // A note already there is the person's now (they may have typed into it): leave it.
        if std::fs::symlink_metadata(&path).is_ok_and(|kind| kind.is_file()) {
            return Ok(path);
        }
        let _ = std::fs::remove_file(&path);
        created(&path, title, text).map_err(|e| Error::io(&path, e))?;
        Ok(path)
    }

    /// Whether `path` is a directory under the root that resolves to the same place it is
    /// spelled: no component of it below the root is a link.
    fn is_inside_as_spelled(&self, path: &Path) -> bool {
        let (Ok(root), Ok(resolved)) = (canonical(&self.root), canonical(path)) else {
            return false;
        };
        let Ok(below) = path.strip_prefix(&self.root) else {
            return false;
        };
        resolved == root.join(below) && resolved.is_dir()
    }

    /// An error unless the directory resolves to `<root>/.sorcerer/notes` itself.
    fn refuse_a_borrowed_directory(&self) -> Result<()> {
        let own = canonical(&self.root)
            .map(|root| root.join(NOTES_DIR))
            .map_err(|e| Error::io(&self.root, e))?;
        let resolved = canonical(&self.dir).map_err(|e| Error::io(&self.dir, e))?;
        if resolved == own {
            return Ok(());
        }
        Err(Error::io(
            &self.dir,
            std::io::Error::other(format!(
                "{NOTES_DIR} leads to {}; notes are written only in the project's own",
                resolved.display()
            )),
        ))
    }

    /// Moves the notes kept in `old` (before 0.3 they were under
    /// `.sorcerer/state/lackey/notes/`) into this directory, then removes `old` when it is
    /// empty. Only plain files move, never a link; a note whose name is already taken here stays
    /// where it was. Nothing happens unless `old` is a directory inside the project that resolves
    /// to where it is spelled (no link on its way, such as a `.sorcerer/state` leading elsewhere).
    ///
    /// Example: `state/lackey/notes/t1-why.md` becomes `.sorcerer/notes/t1-why.md`.
    pub fn move_from(&self, old: &Path) -> NotesMoved {
        if !self.is_inside_as_spelled(old) || std::fs::create_dir_all(&self.dir).is_err() {
            return NotesMoved::default();
        }
        if self.refuse_a_borrowed_directory().is_err() {
            return NotesMoved::default();
        }
        let moved = std::fs::read_dir(old)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .fold(NotesMoved::default(), |mut so_far, entry| {
                let to = self.dir.join(entry.file_name());
                let free = std::fs::symlink_metadata(&to).is_err();
                if free && std::fs::rename(entry.path(), &to).is_ok() {
                    so_far.moved += 1;
                } else {
                    so_far.left.push(entry.path());
                }
                so_far
            });
        let _ = std::fs::remove_dir(old);
        moved
    }
}

/// A task's reply as it goes into the task's note: the text, under the reply's own title as a
/// heading when it has one (a `note`); a final text, titled as the task, has none.
///
/// Example: the note `Tables` with `Kept.` is `## Tables`, a blank line and `Kept.`.
pub fn task_note_entry(task: &TaskRecord, title: &str, text: &str) -> String {
    match title.trim() {
        same if same == title_of(&task.instruction) => text.to_string(),
        own => format!("## {own}\n\n{text}"),
    }
}

/// Writes `# <title>`, a blank line and the text to a file that must not exist yet (nor a link
/// in its place).
fn created(path: &Path, title: &str, text: &str) -> std::io::Result<()> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut file| write!(file, "# {}\n\n{text}\n", title.trim()))
}

/// A title as a file name: lowercase words joined by `-`, at most 40 characters.
///
/// Example: `Late cancellations: research` is `late-cancellations-research`.
pub fn slug_of(title: &str) -> String {
    let words: Vec<String> = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    let slug: String = words.join("-").chars().take(40).collect();
    if slug.is_empty() { "note".into() } else { slug }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes_in(dir: &Path) -> NotesDir {
        NotesDir::under(&canonical(dir).unwrap())
    }

    #[test]
    fn a_task_note_is_written_in_the_notes_directory() {
        let d = tempfile::TempDir::new().unwrap();
        let path = notes_in(d.path())
            .write_task_note("t3", "Why is it slow?", "It reads twice.")
            .unwrap();
        assert!(
            path.ends_with(".sorcerer/notes/t3-why-is-it-slow.md"),
            "{path:?}"
        );
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            "# Why is it slow?\n\nIt reads twice.\n"
        );
    }

    #[test]
    fn writing_a_note_again_keeps_what_the_person_added() {
        let d = tempfile::TempDir::new().unwrap();
        let notes = notes_in(d.path());
        let path = notes.write_task_note("t1", "Why?", "Because.").unwrap();
        let mut typed = std::fs::read_to_string(&path).unwrap();
        typed.push_str("\nFollow-up: and then?\n");
        std::fs::write(&path, &typed).unwrap();
        let again = notes
            .write_task_note("t1", "Why?", "A newer answer.")
            .unwrap();
        assert_eq!(again, path);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), typed);
    }

    #[test]
    fn a_reply_note_is_dated_and_a_second_one_of_the_same_question_gets_two() {
        let d = tempfile::TempDir::new().unwrap();
        let notes = notes_in(d.path());
        let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let first = notes
            .write_reply(day, "Where is total called?", "In checkout.")
            .unwrap();
        assert!(
            first.ends_with(".sorcerer/notes/2026-12-03-where-is-total-called.md"),
            "{first:?}"
        );
        let second = notes
            .write_reply(day, "Where is total called?", "Also in tests.")
            .unwrap();
        assert!(
            second.ends_with("2026-12-03-where-is-total-called-2.md"),
            "{second:?}"
        );
        assert_eq!(
            std::fs::read_to_string(&first).unwrap(),
            "# Where is total called?\n\nIn checkout.\n"
        );
        assert_eq!(
            std::fs::read_to_string(&second).unwrap(),
            "# Where is total called?\n\nAlso in tests.\n"
        );
    }

    #[test]
    fn a_tasks_replies_share_its_note() {
        let d = tempfile::TempDir::new().unwrap();
        let notes = notes_in(d.path());
        let path = notes
            .add_to_task_note("t3", "Rename Order", "First.")
            .unwrap();
        let again = notes
            .add_to_task_note("t3", "Rename Order", "Second.")
            .unwrap();
        assert_eq!(path, again);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "# Rename Order\n\nFirst.\n\nSecond.\n"
        );
    }

    #[test]
    fn old_notes_move_once_and_a_taken_name_stays_behind() {
        let d = tempfile::TempDir::new().unwrap();
        let old = canonical(d.path())
            .unwrap()
            .join(".sorcerer/state/lackey/notes");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("t1-why.md"), "old\n").unwrap();
        std::fs::write(old.join("t2-how.md"), "old two\n").unwrap();
        let notes = notes_in(d.path());
        std::fs::create_dir_all(notes.dir()).unwrap();
        std::fs::write(notes.dir().join("t2-how.md"), "new two\n").unwrap();
        let moved = notes.move_from(&old);
        assert_eq!(moved.moved, 1);
        assert_eq!(moved.left, vec![old.join("t2-how.md")]);
        assert_eq!(
            std::fs::read_to_string(notes.dir().join("t1-why.md")).unwrap(),
            "old\n"
        );
        assert_eq!(
            std::fs::read_to_string(notes.dir().join("t2-how.md")).unwrap(),
            "new two\n"
        );
        let again = notes.move_from(&old);
        assert_eq!(again.moved, 0);
        assert_eq!(again.left, vec![old.join("t2-how.md")]);
        std::fs::remove_file(old.join("t2-how.md")).unwrap();
        assert_eq!(notes.move_from(&old), NotesMoved::default());
        assert!(!old.exists(), "an emptied old place is removed");
    }

    #[test]
    fn a_notes_directory_that_leads_elsewhere_is_not_written_in() {
        use sorcerer_core::adapters::platform::paths::link_to;
        let d = tempfile::TempDir::new().unwrap();
        let elsewhere = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(d.path().join(".sorcerer")).unwrap();
        link_to(elsewhere.path(), &d.path().join(".sorcerer/notes")).unwrap();
        let notes = notes_in(d.path());
        assert!(notes.write_task_note("t1", "Why", "x").is_err());
        assert_eq!(std::fs::read_dir(elsewhere.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_link_where_a_note_goes_is_replaced_not_written_through() {
        use sorcerer_core::adapters::platform::paths::link_to;
        let d = tempfile::TempDir::new().unwrap();
        let elsewhere = tempfile::TempDir::new().unwrap();
        let target = elsewhere.path().join("rc");
        std::fs::write(&target, "keep me\n").unwrap();
        let notes = notes_in(d.path());
        std::fs::create_dir_all(notes.dir()).unwrap();
        link_to(&target, &notes.dir().join("t1-why.md")).unwrap();
        let path = notes.write_task_note("t1", "Why?", "Because.").unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "keep me\n");
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            "# Why?\n\nBecause.\n"
        );
    }

    /// review N3: a link on the way to the old place is not followed.
    #[test]
    fn old_notes_behind_a_link_are_not_moved() {
        use sorcerer_core::adapters::platform::paths::link_to;
        let d = tempfile::TempDir::new().unwrap();
        let elsewhere = tempfile::TempDir::new().unwrap();
        std::fs::create_dir_all(elsewhere.path().join("lackey/notes")).unwrap();
        std::fs::write(elsewhere.path().join("lackey/notes/x.md"), "theirs\n").unwrap();
        std::fs::create_dir_all(d.path().join(".sorcerer")).unwrap();
        link_to(elsewhere.path(), &d.path().join(".sorcerer/state")).unwrap();
        let root = canonical(d.path()).unwrap();
        let notes = NotesDir::under(&root);
        let moved = notes.move_from(&root.join(".sorcerer/state/lackey/notes"));
        assert_eq!(moved, NotesMoved::default());
        assert!(elsewhere.path().join("lackey/notes/x.md").exists());
    }

    #[test]
    fn slugs_are_lowercase_words() {
        assert_eq!(
            slug_of("Late cancellations: research"),
            "late-cancellations-research"
        );
        assert_eq!(slug_of("???"), "note");
    }
}
