//! What writing a file spellbook owns takes, for a generation and for a sync alike: the file's
//! whole text (the template rendered, the owned line on top, parsed), whether a file that is
//! there is spellbook's to write again, and `owned.toml` with the file's entry in it.

use std::path::Path;

use sorcerer_core::domain::facts::parse_errors_of;
use sorcerer_core::domain::language::CommentMarks;
use sorcerer_core::ports::view::CodebaseView;

use crate::domain::generator::{Edit, EditBody, Generator};
use crate::domain::inputs::Values;
use crate::domain::owned_files::{
    OWNED_FILES, OwnedEntry, OwnedFiles, has_owned_header, header_line, with_header,
};
use crate::domain::plan::{OwnedMark, PlanStop, PlannedFile};
use crate::usecases::plan_generation::{PlanDeps, render_in_language};

/// The whole text of an owned file at `path`: (1) the comment marks of its language, which it
/// must have, since the owned line is a comment; (2) the edit's template (or text) rendered
/// with these values; (3) the owned line put on top; (4) the text parsed, a file that would not
/// parse stopping the plan.
///
/// Example: the generator `stow` writing `stow/workouts/workout.rs` from `stow.rs.dt` gives
/// `// spellbook:owned by stow. Edits are lost: …` and then the rendered template.
pub fn owned_text(
    deps: &PlanDeps,
    generator: &Generator,
    values: &Values,
    edit: &Edit,
    path: &str,
) -> Result<String, PlanStop> {
    let comment = comment_marks_of(deps, path)?;
    let language = deps
        .grammars
        .for_path(Path::new(path))
        .map_err(|e| PlanStop::Template(format!("{path}: {e}")))?;
    let rendered = match edit.body() {
        EditBody::Template(name) => {
            let template = &generator.templates[name];
            render_in_language(generator, values, template, path, language.as_deref())?.text
        }
        EditBody::Text(text) => text.clone(),
        // reading the generator refuses `copy` beside `owned`
        EditBody::Copy(_) => {
            return Err(PlanStop::Generator(format!(
                "{path}: owned = true goes without copy"
            )));
        }
    };
    let text = with_header(
        &header_line(&generator.id, edit.body(), &comment),
        &rendered,
    );
    if let Some(loaded) = &language {
        let errors = parse_errors_of(loaded, &text)
            .map_err(|e| PlanStop::Template(format!("{path}: {e}")))?;
        if let Some(line) = errors.first() {
            return Err(PlanStop::DoesNotParse {
                template: made_from_text(edit.body()),
                file: path.into(),
                line: *line,
            });
        }
    }
    Ok(text)
}

/// The comment marks of the file's language; a file no language covers, or whose language has
/// no comment, cannot be owned.
pub fn comment_marks_of(deps: &PlanDeps, path: &str) -> Result<CommentMarks, PlanStop> {
    deps.grammars
        .comment_marks(Path::new(path))
        .ok_or_else(|| PlanStop::OwnedNeedsComments { path: path.into() })
}

/// `templates/rows.rs.dt`, or `its text`.
fn made_from_text(body: &EditBody) -> String {
    match body {
        EditBody::Template(name) => format!("templates/{name}"),
        EditBody::Text(_) | EditBody::Copy(_) => "its text".into(),
    }
}

/// The owned files as the view has them (a plan's view sees what the plan so far writes); none
/// when `owned.toml` is not there.
pub fn owned_files_in(view: &dyn CodebaseView) -> Result<OwnedFiles, PlanStop> {
    let path = Path::new(OWNED_FILES);
    if !view.exists(path) {
        return Ok(OwnedFiles::default());
    }
    let text = view
        .text(path)
        .map_err(|e| PlanStop::OwnedFilesUnreadable(format!("{OWNED_FILES}: {e}")))?;
    OwnedFiles::read(&text).map_err(PlanStop::OwnedFilesUnreadable)
}

/// Whether a file that is there is spellbook's to write again: `owned.toml` lists it and its
/// first line still says spellbook owns it. A person who deletes the line has taken the file
/// back, even while its entry is still listed.
pub fn is_spellbooks(owned: &OwnedFiles, path: &str, text: &str, comment: &CommentMarks) -> bool {
    owned.entry_at(path).is_some() && has_owned_header(text, comment)
}

/// What a person changes instead of an owned file: the root the generator's first root input
/// names, or, when it reads none, the inputs in `owned.toml`. A file whose tables a record
/// approves follows the model only once the generator runs again, so it says so.
///
/// Example: `persistence` over `root = Workout` with a tables input gives `{ generator:
/// "persistence", made_from: "Workout (then run persistence again)" }`.
pub fn owned_mark(generator: &Generator, values: &Values) -> OwnedMark {
    let root = generator
        .inputs
        .iter()
        .find(|(_, input)| input.is_root())
        .and_then(|(name, _)| values.get(name))
        .filter(|value| !value.is_empty());
    let lays_out_tables = generator
        .inputs
        .iter()
        .any(|(_, input)| input.lays_out_tables());
    let made_from = match (root, lays_out_tables) {
        (Some(root), true) => format!("{root} (then run {} again)", generator.id),
        (Some(root), false) => root.to_string(),
        (None, _) => format!("its inputs in {OWNED_FILES}"),
    };
    OwnedMark {
        generator: generator.id.clone(),
        made_from,
    }
}

/// `owned.toml` as the view has it, with an entry for each of these paths (the generator and
/// the inputs it was given), planned against the view's text: a new file, a changed one, or
/// `None` when every entry is listed so already.
///
/// Example: `stow` writing `stow/workouts/workout.rs` with `root = Workout` in a project with no
/// `owned.toml` plans it new, holding that one entry.
pub fn owned_files_planned(
    view: &dyn CodebaseView,
    generator: &Generator,
    values: &Values,
    paths: &[String],
) -> Result<Option<PlannedFile>, PlanStop> {
    if paths.is_empty() {
        return Ok(None);
    }
    let before = owned_files_in(view)?;
    let after = paths.iter().fold(before.clone(), |owned, path| {
        owned.with_entry(OwnedEntry {
            path: path.clone(),
            generator: generator.id.clone(),
            inputs: values.inputs(),
        })
    });
    if after == before {
        return Ok(None);
    }
    let file = match view.exists(Path::new(OWNED_FILES)) {
        true => {
            let text = view
                .text(Path::new(OWNED_FILES))
                .map_err(|e| PlanStop::OwnedFilesUnreadable(format!("{OWNED_FILES}: {e}")))?;
            PlannedFile::changed(OWNED_FILES.into(), text, after.text())
        }
        false => PlannedFile::new_file(OWNED_FILES.into(), after.text()),
    };
    Ok(Some(file))
}
