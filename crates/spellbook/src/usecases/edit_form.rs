//! The form after one edit, as `spellbook.formEdit` replies, and the form as `spellbook.form`
//! replies: the inputs described, what the person has edited (`given`, which the editor keeps
//! and sends back unread), and the inputs to send to `spellbook.plan` as the form stands.
//!
//! The server keeps nothing between requests: everything a reply depends on comes in with the
//! request.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::domain::form_edit::FormEdit;
use crate::domain::form_given::FormGiven;
use crate::domain::generator::Generator;
use crate::usecases::choices_for::InputSources;
use crate::usecases::describe_form::{FormInput, describe_form};

/// Where a form is drawn: the project's root folder, whose name is the built-in `project` as
/// the plan reads it, and the editor's current file relative to that root (or none), whose
/// root or feature an input with no default preselects.
pub struct FormPlace<'a> {
    pub project_root: &'a Path,
    pub here: Option<&'a Path>,
}

/// A form as an editor draws it, and what it sends next.
///
/// Example (JSON, for `shape` after `model` is set to `task`): `{ "given": { "version": 1,
/// "values": { "model": "task" } }, "inputs": [ … ], "plan_inputs": { "model": "task",
/// "plural": "tasks", "style": "plain" } }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditedForm {
    pub given: FormGiven,
    pub inputs: Vec<FormInput>,
    pub plan_inputs: BTreeMap<String, String>,
}

/// The form after the edit: the edit is added to what the person has edited so far, then the
/// form is drawn as [`form_reply`] draws it.
///
/// Example: with `model = task` edited, setting `plural` to `""` gives `plural` the value `""`
/// (and its problem, `Plural is missing`) where it was `tasks`, and sends `plural = ""` to the
/// plan.
pub fn edit_form(
    sources: &InputSources,
    generator: &Generator,
    given: FormGiven,
    place: &FormPlace,
    edit: &FormEdit,
) -> EditedForm {
    let given = match edit {
        FormEdit::Text { text, .. } => given.with_value(edit.input(), text),
    };
    form_reply(sources, generator, given, place)
}

/// The form for what the person has edited: each input described over the edits (and the
/// built-in `project`, as the plan has it), then the inputs to send to the plan. An input not
/// edited takes the value the plan would take, so its default keeps following the inputs it
/// reads.
pub fn form_reply(
    sources: &InputSources,
    generator: &Generator,
    given: FormGiven,
    place: &FormPlace,
) -> EditedForm {
    let as_the_plan_has_it = given.given().with_project_folder(place.project_root);
    let described = describe_form(sources, generator, &as_the_plan_has_it, place.here);
    let plan_inputs = plan_inputs(&described.inputs, &given);
    EditedForm {
        given,
        inputs: described.inputs,
        plan_inputs,
    }
}

/// The inputs to send to `spellbook.plan` as the form stands: every input whose value is not
/// empty, and every input the person emptied (as `""`, so the plan does not fill its default
/// again). An empty value the person did not choose is left out: the plan works it out itself.
///
/// A value sent that the person did not type is one the plan takes anyway, worked out over the
/// same inputs before it, except a choice preselected from the editor's current file, which the
/// plan cannot see and must be sent. A default the form cannot fill (one over the `timestamp`
/// the plan issues) stays empty here, so it is left to the plan.
///
/// Example: with `model = task` typed and `plural` emptied, `{ "model": "task", "plural": "",
/// "style": "plain" }`; `feature`, with no value and not emptied, is left out.
fn plan_inputs(inputs: &[FormInput], given: &FormGiven) -> BTreeMap<String, String> {
    let emptied: BTreeSet<&str> = given.emptied().collect();
    inputs
        .iter()
        .filter(|input| !input.value.is_empty() || emptied.contains(input.name.as_str()))
        .map(|input| (input.name.clone(), input.value.clone()))
        .collect()
}
