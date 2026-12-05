//! The place in the code a change is asked at.

use std::path::{Path, PathBuf};

use sorcerer_core::domain::facts::Facts;
use sorcerer_core::domain::language::Language;
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::domain::unit::{Span, Unit};

use crate::domain::excluded_paths::ExcludedPaths;
use crate::domain::hole_here::{hole_unit_at, line_unit_at};
use crate::domain::instruction_note::InstructionNotes;

use super::request_and_result::{ChangeDeps, ChangeRefused, ChangeRequest};

/// The place in the code a change is asked at.
pub(super) struct Site {
    pub(super) file: PathBuf,
    pub(super) language: Language,
    /// The file's text as the view has it (the editor's when open).
    pub(super) text: String,
    pub(super) unit: Unit,
    /// The unit's lines, or the person's selection.
    pub(super) span: Span,
    pub(super) facts: Facts,
    /// The `conjure:` notes in or just above the unit, which the change takes out.
    pub(super) notes: InstructionNotes,
}

/// The unit under the cursor (or at the start of the selection) and its facts. When the parser
/// lost the unit, the broken region around the cursor stands in for it, for the writer to repair.
/// A line in no unit that holds a spellbook hole (in a template, say, or a language with no
/// units) is that hole's own line. A line in no unit, no broken region and no hole is the line
/// itself (the selected lines, when some are), so a change can be asked anywhere in a file of a
/// language. A file that is fenced or excluded is refused, and a file of no language is
/// `OutsideAUnit`.
pub(super) fn find_site(request: &ChangeRequest, deps: &ChangeDeps) -> Result<Site, ChangeRefused> {
    refuse_a_file_not_to_touch(&request.file, deps)?;
    let failed = |e: sorcerer_core::Error| ChangeRefused::Failed(e.to_string());
    let language = deps
        .project
        .languages
        .for_path(&request.file)
        .ok_or(ChangeRefused::OutsideAUnit)?;
    let text = deps.view.text(&request.file).map_err(failed)?;
    let anchor = request.selection.map_or(request.line, |lines| lines.start);
    let (unit, facts) = place_of(request, &text, anchor, deps).map_err(failed)?;
    let notes = InstructionNotes::in_unit(
        &request.file,
        &text,
        unit.span,
        language.comment_marks().as_ref(),
    );
    Ok(Site {
        file: request.file.clone(),
        span: request.selection.unwrap_or(unit.span),
        language: language.clone(),
        text,
        unit,
        facts,
        notes,
    })
}

/// Refuses a file a model is never shown (fenced) or conjure never writes (`exclude`), before
/// any model is called.
fn refuse_a_file_not_to_touch(file: &Path, deps: &ChangeDeps) -> Result<(), ChangeRefused> {
    if !deps.fences.allows(file) {
        return Err(ChangeRefused::Failed(format!(
            "{} is fenced: a model is never shown it",
            forward_slashes(file)
        )));
    }
    let excluded =
        ExcludedPaths::from_config(deps.config, deps.name_case).map_err(ChangeRefused::Failed)?;
    if excluded.excludes(file, deps.fences) {
        return Err(ChangeRefused::Excluded(forward_slashes(file)));
    }
    Ok(())
}

/// The unit or broken region at the anchor with its facts; else the hole on that line; else the
/// line itself, or the selected lines.
fn place_of(
    request: &ChangeRequest,
    text: &str,
    anchor: u32,
    deps: &ChangeDeps,
) -> sorcerer_core::Result<(Unit, Facts)> {
    if let Some(unit) = unit_at(request, anchor, deps)? {
        let facts = deps.view.facts(&request.file, &unit)?;
        return Ok((unit, facts));
    }
    let unit = hole_unit_at(text, anchor)
        .unwrap_or_else(|| line_unit_at(text, request.selection.unwrap_or(line_span(anchor))));
    Ok((unit, Facts::default()))
}

fn line_span(line: u32) -> Span {
    Span {
        start: line,
        end: line,
    }
}

/// The unit or broken region at the line, when the file's language has units at all.
fn unit_at(
    request: &ChangeRequest,
    anchor: u32,
    deps: &ChangeDeps,
) -> sorcerer_core::Result<Option<Unit>> {
    match deps.project.languages.with_units_for_path(&request.file) {
        Some(_) => deps.view.unit_or_broken_region_at(&request.file, anchor),
        None => Ok(None),
    }
}
