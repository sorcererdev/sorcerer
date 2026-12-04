//! *Keep this task (save its N files)*: the action on a task's mark that asks the editor to
//! save the files the task wrote. lackey never saves by itself (R9); it asks, and the editor's
//! saves keep the task like any save does (`keep_on_save`).

use std::path::PathBuf;

use lsp_types::MessageType;
use serde_json::json;
use sorcerer_lsp::uri_of;

use crate::domain::log_text::files_text;
use crate::domain::task_view::FileSaved;

use super::server_state::Server;
use super::tasks::ShownFile;

/// The notification an editor lists in `initializationOptions.handles` to be asked to save.
const SAVE_METHOD: &str = "sorcerer/save";

/// What keeping a task does with its files: the ones the editor is asked to save, and the ones
/// that cannot be saved because the person closed them without saving, so the task's write in
/// them is gone.
///
/// Example: a task that wrote `a.txt`, `b.txt` and `c.txt`, with `c.txt` closed unsaved, plans to
/// save `a.txt` and `b.txt` and to say that `c.txt` is lost. A file already saved is neither.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct KeepPlan {
    /// The editor's paths of the files to save.
    to_save: Vec<PathBuf>,
    /// The project's names of the files the task's write was lost in.
    lost: Vec<String>,
}

impl KeepPlan {
    pub(super) fn of(files: &[ShownFile]) -> KeepPlan {
        let named = |saved: FileSaved| files.iter().filter(move |file| file.saved == saved);
        KeepPlan {
            to_save: named(FileSaved::Unsaved)
                .map(|file| file.editor_path.clone())
                .collect(),
            lost: named(FileSaved::ClosedUnsaved)
                .map(|file| file.relative.clone())
                .collect(),
        }
    }

    /// The title of the action: how many files it saves, and how many cannot be saved.
    ///
    /// Examples: `lackey: Keep this task (save its 3 files)`,
    /// `lackey: Keep this task (save its 1 file; 1 was closed unsaved)`,
    /// `lackey: Keep this task (its 2 files were closed unsaved)`.
    pub(super) fn title(&self) -> String {
        let inside = match (self.to_save.len(), self.lost.len()) {
            (to_save, 0) => format!("save its {}", files_text(to_save)),
            (0, 1) => "its 1 file was closed unsaved".to_string(),
            (0, lost) => format!("its {lost} files were closed unsaved"),
            (to_save, lost) => {
                format!("save its {}; {lost} closed unsaved", files_text(to_save))
            }
        };
        format!("lackey: Keep this task ({inside})")
    }
}

impl Server {
    /// *Keep this task*: the editor is asked to save the task's unsaved files
    /// (`sorcerer/save`), or, when it does not handle that, told which to save. The files
    /// closed unsaved are named as lost. Nothing is recorded here: the saves that follow keep
    /// the task, and a task that waits on its question keeps waiting.
    pub(super) fn keep_task(&self, id: &str) {
        let plan = KeepPlan::of(&self.files_of_task(id));
        self.ask_to_save(&plan);
        if !plan.lost.is_empty() {
            self.client
                .say(MessageType::WARNING, &lost_text(&plan.lost));
        }
    }

    /// The title of the action on the task `id`.
    pub(super) fn keep_title(&self, id: &str) -> String {
        KeepPlan::of(&self.files_of_task(id)).title()
    }

    fn ask_to_save(&self, plan: &KeepPlan) {
        if plan.to_save.is_empty() {
            return;
        }
        let uris: Vec<String> = plan
            .to_save
            .iter()
            .map(|path| uri_of(path).as_str().to_string())
            .collect();
        if !self
            .client
            .notify_sorcerer(SAVE_METHOD, json!({ "uris": uris }))
        {
            let names = plan.to_save.iter().filter_map(|path| self.relative(path));
            self.client.say(
                MessageType::INFO,
                &save_these_text(&names.collect::<Vec<_>>()),
            );
        }
    }
}

/// What a client that cannot be asked to save is told.
fn save_these_text(names: &[String]) -> String {
    format!(
        "lackey: save these files to keep the task: {}",
        names.join(", ")
    )
}

/// What the person is told of the files that were closed without saving.
fn lost_text(names: &[String]) -> String {
    format!(
        "lackey: closed without saving, so the task's write is lost: {}",
        names.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, saved: FileSaved) -> ShownFile {
        ShownFile {
            saved,
            ..ShownFile::first_written(
                name.into(),
                PathBuf::from("/p").join(name),
                Some("x = 1\n".into()),
                "x = 2\n".into(),
            )
        }
    }

    #[test]
    fn only_the_unsaved_files_are_saved_and_the_closed_ones_are_lost() {
        let plan = KeepPlan::of(&[
            file("a.txt", FileSaved::Unsaved),
            file("b.txt", FileSaved::Saved),
            file("c.txt", FileSaved::ClosedUnsaved),
            file("d.txt", FileSaved::Unsaved),
        ]);
        assert_eq!(
            plan,
            KeepPlan {
                to_save: vec![PathBuf::from("/p/a.txt"), PathBuf::from("/p/d.txt")],
                lost: vec!["c.txt".into()],
            }
        );
        assert_eq!(
            plan.title(),
            "lackey: Keep this task (save its 2 files; 1 closed unsaved)"
        );
    }

    #[test]
    fn the_title_says_how_many_can_be_saved_and_how_many_cannot() {
        let title = |files: &[ShownFile]| KeepPlan::of(files).title();
        let unsaved = |name: &str| file(name, FileSaved::Unsaved);
        let closed = |name: &str| file(name, FileSaved::ClosedUnsaved);
        assert_eq!(
            title(&[unsaved("a"), unsaved("b"), unsaved("c")]),
            "lackey: Keep this task (save its 3 files)"
        );
        assert_eq!(
            title(&[unsaved("a")]),
            "lackey: Keep this task (save its 1 file)"
        );
        assert_eq!(
            title(&[closed("a")]),
            "lackey: Keep this task (its 1 file was closed unsaved)"
        );
        assert_eq!(
            title(&[closed("a"), closed("b")]),
            "lackey: Keep this task (its 2 files were closed unsaved)"
        );
    }
}
