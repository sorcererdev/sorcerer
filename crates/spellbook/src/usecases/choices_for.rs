//! Inputs resolved in the generator's order, and the choices an enum input has now.

use std::path::{Path, PathBuf};

use sorcerer_core::domain::templates::fill;
use sorcerer_core::ports::view::CodebaseView;

use crate::domain::generator::{Generator, Input, InputKind, NewValues, QueryValue, same_name};
use crate::domain::inputs::{
    EmptyQuery, Given, InputStop, Values, is_a_name, query_choice_holding, query_choices,
};
use crate::domain::list_items::ListItem;

/// Every input had, then the derived names; or why not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    Ready(Values),
    Stop(InputStop),
}

/// Resolves the generator's inputs in its order, then the built-ins `project` and `timestamp`
/// (when given: the plan sets them from the project's folder and its clock), then its derived
/// names. Each input is the value given (an enum's checked against its choices, an ident's
/// against what a name is); when none is given, an enum with one choice takes it, then the
/// input's `default` (a template over the built-ins and the inputs before it), then empty for an
/// optional one; otherwise the generation stops asking for it, with its choices.
///
/// Example: in bistro, with `service=booking` and `command=cancel_table` given, `app` is
/// `bistro` (the only folder under `src/` holding `main.py`).
pub fn resolve_inputs(view: &dyn CodebaseView, generator: &Generator, given: &Given) -> Resolved {
    match resolve_up_to(view, generator, given, generator.inputs.len())
        .map(|values| values.with_built_ins(generator, given))
        .map(|values| values.with_tables(&generator.tables))
        .and_then(|values| values.with_derived(generator).map_err(InputStop::Template))
    {
        Ok(values) => Resolved::Ready(values),
        Err(stop) => Resolved::Stop(stop),
    }
}

/// The values an input may take now: an enum's choices from the project, after the inputs
/// before it are resolved; nothing for an input of another kind.
///
/// Example: in bistro with a `kitchen/models/` folder added, `service` has
/// `["booking", "kitchen"]`.
pub fn choices_for(
    view: &dyn CodebaseView,
    generator: &Generator,
    given: &Given,
    input: &str,
) -> Result<Vec<String>, InputStop> {
    let position = generator
        .inputs
        .iter()
        .position(|(name, _)| name == input)
        .ok_or_else(|| InputStop::Template(format!("the generator has no input {input}")))?;
    if let InputKind::Fixed { choices } = &generator.inputs[position].1.kind {
        // The list is the generator's own: no earlier input is needed to know it.
        return Ok(choices.clone());
    }
    let before = resolve_up_to(view, generator, given, position)?;
    enum_choices(
        view,
        generator,
        &before,
        input,
        &generator.inputs[position].1,
    )
}

/// The first `count` inputs resolved, in order; a list input is read into its items too.
fn resolve_up_to(
    view: &dyn CodebaseView,
    generator: &Generator,
    given: &Given,
    count: usize,
) -> Result<Values, InputStop> {
    generator.inputs[..count]
        .iter()
        .try_fold(Values::default(), |values, (name, input)| {
            let value = resolve_one(view, generator, given, &values, name, input)?;
            let items = list_items(generator, name, input, &value)?;
            if let Some(items) = &items {
                targets_exist(view, generator, &values, name, input, items)?;
            }
            let values = values.with_input(name, &value);
            match items {
                Some(items) => Ok(values.with_list(name, items)),
                None => Ok(values),
            }
        })
}

/// A list input's value read into its items by its pattern; `None` for another kind. An item
/// that does not follow the pattern stops, naming the input, the item and why.
pub(crate) fn list_items(
    generator: &Generator,
    name: &str,
    input: &Input,
    value: &str,
) -> Result<Option<Vec<ListItem>>, InputStop> {
    let InputKind::List {
        pattern, keys_of, ..
    } = &input.kind
    else {
        return Ok(None);
    };
    pattern
        .items(value, keys_of, &generator.tables)
        .map(Some)
        .map_err(|problem| InputStop::BadItem {
            input: name.into(),
            item: problem.item,
            why: problem.why,
        })
}

/// Every filled part a `must_exist` covers names a value its query finds, for the items whose
/// other parts match its `when`; the first that does not stops, naming the generator that would
/// make it. An empty part is not checked. Names are compared in snake form, so `Exercises`
/// names the table `exercises`.
///
/// Example: `exercise:ref:exercises` with `must_exist = { query = "tables", made_by = "crud",
/// when = { kind = "ref" } }` and no `exercises` among the tables stops with
/// `` `exercises` does not exist yet: run `spellbook new crud` for it first ``.
pub(crate) fn targets_exist(
    view: &dyn CodebaseView,
    generator: &Generator,
    before: &Values,
    name: &str,
    input: &Input,
    items: &[ListItem],
) -> Result<(), InputStop> {
    let InputKind::List { parts, .. } = &input.kind else {
        return Ok(());
    };
    for (part, must) in parts
        .iter()
        .filter_map(|(part, hints)| Some((part, hints.must_exist.as_ref()?)))
    {
        let checked: Vec<&str> = items
            .iter()
            .filter(|item| {
                must.when
                    .iter()
                    .all(|(other, wanted)| item.part(other) == Some(wanted.as_str()))
            })
            .filter_map(|item| item.part(part).filter(|value| !value.is_empty()))
            .collect();
        if checked.is_empty() {
            continue;
        }
        let found = query_values(view, generator, before, &must.query)?;
        if let Some(missing) = checked
            .into_iter()
            .find(|value| !found.iter().any(|f| same_name(f, value)))
        {
            return Err(InputStop::DoesNotExist {
                input: name.into(),
                value: missing.into(),
                made_by: must.made_by.clone(),
            });
        }
    }
    Ok(())
}

/// One input resolved after the ones before it: the value given, checked, else what the input is
/// when nobody gives it (see [`resolve_inputs`]).
pub(crate) fn resolve_one(
    view: &dyn CodebaseView,
    generator: &Generator,
    given: &Given,
    before: &Values,
    name: &str,
    input: &Input,
) -> Result<String, InputStop> {
    let choices = enum_choices(view, generator, before, name, input)?;
    match given.get(name) {
        Some("") => given_empty(name, input, choices),
        Some(value) => checked(name, value, input, choices),
        None => {
            let default = before.default_of(generator, given, name, input)?;
            untold(name, input, default, choices)
        }
    }
}

/// A value given empty: empty for an optional input, even over its default or its only choice
/// (the person chose nothing); missing for a required one.
fn given_empty(name: &str, input: &Input, choices: Vec<String>) -> Result<String, InputStop> {
    if input.optional {
        Ok(String::new())
    } else {
        Err(missing(name, input, choices))
    }
}

/// A value given: an enum's must be a choice, an ident's a name. An enum with `allow_new` also
/// takes a name none of its choices is; a value that is a choice written another way
/// (`Workouts` for `workouts`) is that choice.
fn checked(
    name: &str,
    value: &str,
    input: &Input,
    choices: Vec<String>,
) -> Result<String, InputStop> {
    match &input.kind {
        InputKind::Enum {
            allow_new: NewValues::Allowed,
            ..
        } => new_or_existing(name, value, input, &choices),
        InputKind::Enum { .. } | InputKind::Fixed { .. }
            if !choices.iter().any(|choice| choice == value) =>
        {
            Err(InputStop::NotAChoice {
                input: name.into(),
                given: value.into(),
                choices,
            })
        }
        InputKind::Ident if !is_a_name(value) => Err(InputStop::NotAName {
            input: name.into(),
            given: value.into(),
        }),
        _ => Ok(value.to_string()),
    }
}

/// A value for an enum that takes new names: the choice it names (compared in snake form), else
/// the value itself when it is a name.
fn new_or_existing(
    name: &str,
    value: &str,
    input: &Input,
    choices: &[String],
) -> Result<String, InputStop> {
    if !input.is_new(value, choices) {
        let existing = choices.iter().find(|choice| same_name(choice, value));
        return Ok(existing.map_or_else(|| value.to_string(), Clone::clone));
    }
    if is_a_name(value) {
        Ok(value.to_string())
    } else {
        Err(InputStop::NotAName {
            input: name.into(),
            given: value.into(),
        })
    }
}

/// No value given: one choice, the filled default (checked as a given value is), empty when
/// optional, else the question.
fn untold(
    name: &str,
    input: &Input,
    default: Option<String>,
    choices: Vec<String>,
) -> Result<String, InputStop> {
    if let [only] = choices.as_slice() {
        return Ok(only.clone());
    }
    if let Some(default) = default {
        return checked(name, &default, input, choices);
    }
    if input.optional {
        return Ok(String::new());
    }
    Err(missing(name, input, choices))
}

/// The stop for an input nobody gave a value: its name, label and choices.
fn missing(name: &str, input: &Input, choices: Vec<String>) -> InputStop {
    InputStop::Missing {
        input: name.into(),
        label: input.label_text().to_string(),
        choices,
    }
}

/// An enum's choices now (a fixed list as written); none for another kind. A query that finds
/// nothing stops, unless the enum takes new names.
pub(crate) fn enum_choices(
    view: &dyn CodebaseView,
    generator: &Generator,
    before: &Values,
    name: &str,
    input: &Input,
) -> Result<Vec<String>, InputStop> {
    let (one_of, allow_new) = match &input.kind {
        InputKind::Enum { one_of, allow_new } => (one_of, *allow_new),
        InputKind::Fixed { choices } => return Ok(choices.clone()),
        _ => return Ok(Vec::new()),
    };
    let found = found_by_query(view, generator, before, one_of)?;
    if found.values.is_empty() && allow_new == NewValues::Refused {
        return Err(InputStop::NoChoices {
            input: name.into(),
            query: EmptyQuery {
                glob: found.glob,
                exclude: found.exclude,
                known: before.inputs(),
            },
        });
    }
    Ok(found.values)
}

/// The values a generator's query finds now, its globs filled with the inputs resolved so far.
pub fn query_values(
    view: &dyn CodebaseView,
    generator: &Generator,
    before: &Values,
    query: &str,
) -> Result<Vec<String>, InputStop> {
    found_by_query(view, generator, before, query).map(|found| found.values)
}

/// The choice of a generator's query whose match holds the path `here` (relative to the
/// root), its globs filled with the inputs resolved so far; `None` when no match holds it.
///
/// Example: for `src/f/*/routes.py` read as the parent folder, `src/f/billing/models.py` is
/// under the choice `billing`.
pub fn query_choice_holding_here(
    view: &dyn CodebaseView,
    generator: &Generator,
    before: &Values,
    query: &str,
    here: &Path,
) -> Result<Option<String>, InputStop> {
    let found = found_by_query(view, generator, before, query)?;
    query_choice_holding(&found.files, &found.glob, &found.exclude, found.value, here)
        .map_err(|why| InputStop::Template(format!("[query.{query}] {why}")))
}

/// What a query found, with the globs it was filled into and the files it looked at.
struct Found {
    glob: String,
    exclude: Vec<String>,
    values: Vec<String>,
    files: Vec<PathBuf>,
    value: QueryValue,
}

fn found_by_query(
    view: &dyn CodebaseView,
    generator: &Generator,
    before: &Values,
    name: &str,
) -> Result<Found, InputStop> {
    let query = generator
        .queries
        .get(name)
        .ok_or_else(|| InputStop::Template(format!("[query.{name}] is missing")))?;
    let glob = fill(&query.glob, &before.pairs())
        .map_err(|why| InputStop::Template(format!("[query.{name}] glob: {why}")))?;
    let exclude = query
        .exclude
        .iter()
        .map(|pattern| fill(pattern, &before.pairs()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|why| InputStop::Template(format!("[query.{name}] exclude: {why}")))?;
    let files = view
        .glob("**")
        .map_err(|e| InputStop::Template(format!("the project's files: {e}")))?;
    let values = query_choices(&files, &glob, &exclude, query.value)
        .map_err(|why| InputStop::Template(format!("[query.{name}] {why}")))?;
    Ok(Found {
        glob,
        exclude,
        values,
        files,
        value: query.value,
    })
}
