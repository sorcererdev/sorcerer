//! The form after one edit, as `spellbook.formEdit` replies, and the form as `spellbook.form`
//! replies: the inputs described, what the person has edited (`given`, which the editor keeps
//! and sends back unread), and the inputs to send to `spellbook.plan` as the form stands.
//!
//! The server keeps nothing between requests: everything a reply depends on comes in with the
//! request.

use std::collections::BTreeMap;
use std::path::Path;

use crate::domain::form_edit::FormEdit;
use crate::domain::form_given::FormGiven;
use crate::domain::generator::Generator;
use crate::domain::inputs::root_pair_names;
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
/// form is drawn as [`form_reply`] draws it. An edit of an input the generator does not declare
/// is refused, so a client's typo is not kept in `given` for good.
///
/// Example: with `model = task` edited, setting `plural` to `""` gives `plural` the value `""`
/// (and its problem, `Plural is missing`) where it was `tasks`, and sends `plural = ""` to the
/// plan; setting `modle` is [`UnknownInput`].
pub fn edit_form(
    sources: &InputSources,
    generator: &Generator,
    given: FormGiven,
    place: &FormPlace,
    edit: &FormEdit,
) -> Result<EditedForm, UnknownInput> {
    if !generator.has_input(edit.input()) {
        return Err(UnknownInput {
            generator: generator.id.clone(),
            input: edit.input().to_string(),
        });
    }
    let given = match edit {
        FormEdit::Text { input, text } => given.with_value(input, text),
    };
    Ok(form_reply(sources, generator, given, place))
}

/// An edit named an input the generator does not declare.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownInput {
    pub generator: String,
    pub input: String,
}

/// What an edit of an input the generator lacks is told: `the generator shape has no input
/// modle`.
pub fn unknown_input_text(unknown: &UnknownInput) -> String {
    format!(
        "the generator {} has no input {}",
        unknown.generator, unknown.input
    )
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

/// The inputs to send to `spellbook.plan` as the form stands, walked in the form's order: every
/// input the person edited (one emptied as `""`, so the plan does not fill its default again),
/// and every other input with a value whose default reads only inputs sent before it. The rest
/// is left out, and the plan works it out itself over what is sent.
///
/// Why the second rule: an input the person did not type is sent only when the plan would take
/// the same value anyway. The form works a default out over the same inputs before it as the
/// plan, but not always over the same values: the form has no `timestamp` (the plan issues
/// one), so a default over it cannot be filled and is empty, and an input whose default reads
/// that one is filled over the empty text. Sending only what reads sent inputs leaves the whole
/// chain to the plan. A choice preselected from the editor's current file has no default, so
/// it is sent: the plan has no current file.
///
/// Example: on `shape`, `model = task` typed and `plural` emptied give `{ "model": "task",
/// "plural": "", "style": "plain" }`; `feature`, empty and not edited, is left out. With
/// `stamp` defaulting to `m{= timestamp =}` and `file` to `{= stamp =}_init`, the form shows
/// `stamp` empty and `file` as `_init`, and sends neither; the plan makes them
/// `m20261122120000` and `m20261122120000_init`. Once `stamp` is typed (`m1`), `file` (`m1_init`)
/// is sent too.
fn plan_inputs(inputs: &[FormInput], given: &FormGiven) -> BTreeMap<String, String> {
    inputs.iter().fold(BTreeMap::new(), |mut sent, input| {
        if given.is_edited(&input.name) || is_the_plans_value(input, inputs, &sent) {
            sent.insert(input.name.clone(), input.value.clone());
        }
        sent
    })
}

/// Whether an input the person did not edit has the value the plan would take: it has one, and
/// each input its default reads is sent already (a name no input of the form gives, such as an
/// input `asked_when` leaves out, reads the same in both).
fn is_the_plans_value(
    input: &FormInput,
    inputs: &[FormInput],
    sent: &BTreeMap<String, String>,
) -> bool {
    !input.value.is_empty()
        && input
            .default_uses
            .iter()
            .filter_map(|used| input_read_as(used, inputs))
            .all(|source| sent.contains_key(source))
}

/// The input of the form a default reads by this name: the input of that name, else the root
/// input whose feature, file or fact it is (`root_feature` is `root`'s).
fn input_read_as<'f>(used: &str, inputs: &'f [FormInput]) -> Option<&'f str> {
    let names = || inputs.iter().map(|input| input.name.as_str());
    names()
        .find(|name| *name == used)
        .or_else(|| names().find(|name| root_pair_names(name).iter().any(|pair| pair == used)))
}
