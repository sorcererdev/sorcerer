//! Inputs resolved in the generator's order, and the choices an enum input has now.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use sorcerer_core::domain::template_blocks::Datum;
use sorcerer_core::domain::templates::fill;
use sorcerer_core::ports::view::CodebaseView;

use crate::domain::aggregate::Aggregate;
use crate::domain::aggregate_text::no_model_toml_text;
use crate::domain::generator::{
    Asked, Generator, Input, InputKind, MustExist, NewValues, QueryValue, ROOTS, same_name,
};
use crate::domain::inputs::{
    EmptyQuery, Given, InputStop, Values, is_a_name, query_choice_holding, query_choices,
};
use crate::domain::list_items::{PartKeys, ReadItem, ReadItems};
use crate::domain::picks::Picked;
use crate::ports::records::Records;
use crate::ports::shapes::Shapes;
use crate::usecases::find_aggregates::{
    FoundAggregates, NameStop, RootChoice, bare_root_name, find_aggregates, name_stop_text,
};
use crate::usecases::pick_offer::{pick_offer, remembered_value};
use crate::usecases::propose_tables::{TablesAsked, propose_tables};

/// Where inputs read the project: its files, the shape of each file's types (which an input
/// over spellbook's own query `roots` reads, to find the aggregates), and the aggregates'
/// records (which seed a tables input). The aggregates are read once, the first time an input
/// needs them, and kept for the rest of the request: build one `InputSources` per request, over
/// the files as they are now.
pub struct InputSources<'a> {
    pub view: &'a dyn CodebaseView,
    pub shapes: &'a dyn Shapes,
    pub records: &'a dyn Records,
    aggregates: OnceLock<Result<FoundAggregates, InputStop>>,
}

impl<'a> InputSources<'a> {
    pub fn new(
        view: &'a dyn CodebaseView,
        shapes: &'a dyn Shapes,
        records: &'a dyn Records,
    ) -> InputSources<'a> {
        InputSources {
            view,
            shapes,
            records,
            aggregates: OnceLock::new(),
        }
    }
}

/// Every input had, then the derived names; or why not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    Ready(Values),
    Stop(InputStop),
}

/// Resolves the generator's inputs in its order, then the built-ins `project` and `timestamp`
/// (when given: the plan sets them from the project's folder and its clock), then its derived
/// names. Each input is the value given (an enum's checked against its choices, an ident's
/// against what a name is); when none is given, the input's `default` (a template over the
/// built-ins and the inputs before it), then the only choice of an enum that takes no new name,
/// then empty for an optional one; otherwise the generation stops asking for it, with its
/// choices. A root input's
/// value is a root's name, and its model is bound beside it for template bodies.
///
/// Example: in bistro, with `service=booking` and `command=cancel_table` given, `app` is
/// `bistro` (the only folder under `src/` holding `main.py`).
pub fn resolve_inputs(sources: &InputSources, generator: &Generator, given: &Given) -> Resolved {
    match resolve_up_to(sources, generator, given, generator.inputs.len())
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
    sources: &InputSources,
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
    let before = resolve_up_to(sources, generator, given, position)?;
    enum_choices(
        sources,
        generator,
        &before,
        input,
        &generator.inputs[position].1,
    )
}

/// The first `count` inputs resolved, in order: an input `asked_when` leaves out is empty; a
/// picks input keeps what it ticked; any other is resolved by [`resolved_input`].
fn resolve_up_to(
    sources: &InputSources,
    generator: &Generator,
    given: &Given,
    count: usize,
) -> Result<Values, InputStop> {
    generator.inputs[..count]
        .iter()
        .try_fold(Values::default(), |values, (name, input)| {
            if input.asked_when.asked(&values.pairs()) == Asked::No {
                if given.get(name).is_some_and(|value| !value.is_empty()) {
                    return Err(InputStop::Template(not_asked_text(name, input)));
                }
                return Ok(values.with_unasked(name));
            }
            if input.is_picks() {
                let (value, picked) = resolve_picks(sources, generator, given, &values, name)?;
                return Ok(values.with_input(name, &value).with_picks(name, picked));
            }
            resolved_input(sources, generator, given, values, name, input)
        })
}

/// The values with one more input resolved: a list input is read into its items too, and
/// stops with the first item's problem; a tables input lays out its tables, and stops when they
/// cannot be.
fn resolved_input(
    sources: &InputSources,
    generator: &Generator,
    given: &Given,
    values: Values,
    name: &str,
    input: &Input,
) -> Result<Values, InputStop> {
    let value = resolve_one(sources, generator, given, &values, name, input)?;
    let read = list_read(sources, generator, &values, input, &value)?;
    let values = with_model_of_root(sources, generator, values, name, input, &value)?
        .with_input(name, &value);
    let values = with_tables_laid_out(sources, generator, values, name, input)?;
    let Some(read) = read else {
        return Ok(values);
    };
    match read.first_problem() {
        Some(why) => Err(InputStop::BadItem {
            input: name.into(),
            why: why.to_string(),
        }),
        None => Ok(values.with_list(name, read.items())),
    }
}

/// "writes is not asked here (it is asked when root_shared is true)": a value given for an input
/// `asked_when` leaves out would be dropped without a word.
fn not_asked_text(name: &str, input: &Input) -> String {
    let when: Vec<String> = input
        .asked_when
        .0
        .iter()
        .map(|(fact, value)| format!("{fact} is {value}"))
        .collect();
    format!(
        "{name} is not asked here (it is asked when {})",
        when.join(" and ")
    )
}

/// A picks input's value and what it ticks: the value given, else every new item of the offer
/// (see [`pick_offer`]); a name the offer lacks stops.
pub(crate) fn resolve_picks(
    sources: &InputSources,
    generator: &Generator,
    given: &Given,
    before: &Values,
    name: &str,
) -> Result<(String, Picked), InputStop> {
    let offer = pick_offer(sources, generator, before, name)?;
    let value = given
        .get(name)
        .map_or_else(|| offer.default_value(), str::to_string);
    let picked = offer.picked(&value)?;
    Ok((value, picked))
}

/// These values and a root input's model, when the input is a root with a value.
fn with_model_of_root(
    sources: &InputSources,
    generator: &Generator,
    values: Values,
    name: &str,
    input: &Input,
    value: &str,
) -> Result<Values, InputStop> {
    if !input.is_root() || value.is_empty() {
        return Ok(values);
    }
    let model = root_model(sources, generator, name, value)?;
    Ok(values.with_model(name, model))
}

/// These values and a tables input's tables, laid out for the root its `of` names (its value,
/// the changes, is among the values already); the values as they are for another input.
fn with_tables_laid_out(
    sources: &InputSources,
    generator: &Generator,
    values: Values,
    name: &str,
    input: &Input,
) -> Result<Values, InputStop> {
    let InputKind::Tables { of } = &input.kind else {
        return Ok(values);
    };
    let asked = TablesAsked {
        input: name,
        changes: values.get(name).unwrap_or_default(),
        root_input: of,
        root: values.get(of).unwrap_or_default(),
    };
    let proposed = propose_tables(sources, generator, &asked)?;
    Ok(values.with_layout(name, proposed))
}

/// A list input's value read into its items by its pattern, each with its problem, the targets
/// its parts must name checked; `None` for another kind. Only a query that cannot be read
/// stops.
pub(crate) fn list_read(
    sources: &InputSources,
    generator: &Generator,
    before: &Values,
    input: &Input,
    value: &str,
) -> Result<Option<ReadItems>, InputStop> {
    let InputKind::List {
        pattern, keys_of, ..
    } = &input.kind
    else {
        return Ok(None);
    };
    let keys = PartKeys {
        keys_of,
        tables: &generator.tables,
    };
    let read = pattern.read_items(value, keys);
    targets_exist(sources, generator, before, input, read).map(Some)
}

/// The items with a problem added to each that has none yet and whose part a `must_exist`
/// covers names a value its query does not find (only for the items whose other parts match
/// its `when`; an empty part is not checked). Names are compared in snake form, so `Exercises`
/// names the table `exercises`. A query is read only when some item needs it.
///
/// Example: `exercise:ref:exercises` with `must_exist = { query = "tables", made_by = "crud",
/// when = { kind = "ref" } }` and no `exercises` among the tables gets the problem
/// `"exercises" does not exist yet: make it first with crud.`
pub(crate) fn targets_exist(
    sources: &InputSources,
    generator: &Generator,
    before: &Values,
    input: &Input,
    read: ReadItems,
) -> Result<ReadItems, InputStop> {
    let InputKind::List { parts, .. } = &input.kind else {
        return Ok(read);
    };
    parts
        .iter()
        .filter_map(|(part, hints)| Some((part, hints.must_exist.as_ref()?)))
        .try_fold(read, |read, (part, must)| {
            let needs_query = read
                .0
                .iter()
                .any(|read_item| target_to_check(read_item, part, must).is_some());
            if !needs_query {
                return Ok(read);
            }
            let found = query_values(sources, generator, before, &must.query)?;
            // A root shared by two features is found spelled with its feature
            // (`catalog::Exercise`); a part may name it bare.
            let names_it = |found: &String, value: &str| {
                same_name(found, value)
                    || (must.query == ROOTS && same_name(bare_root_name(found), value))
            };
            let missing = |value: &str| !found.iter().any(|f| names_it(f, value));
            Ok(ReadItems(
                read.0
                    .into_iter()
                    .map(|read_item| match target_to_check(&read_item, part, must) {
                        Some(value) if missing(value) => {
                            let problem = does_not_exist_text(value, &must.made_by);
                            read_item.with_problem(problem)
                        }
                        _ => read_item,
                    })
                    .collect(),
            ))
        })
}

/// The value of the part a `must_exist` checks in an item, when the item has no problem yet,
/// matches the `when` and has the part filled.
fn target_to_check<'r>(read_item: &'r ReadItem, part: &str, must: &MustExist) -> Option<&'r str> {
    let item = &read_item.item;
    let wanted = must
        .when
        .iter()
        .all(|(other, value)| item.part(other) == Some(value.as_str()));
    let value = item.part(part).filter(|value| !value.is_empty())?;
    (read_item.problem.is_none() && wanted).then_some(value)
}

/// `"people" does not exist yet: make it first with crud.`
fn does_not_exist_text(value: &str, made_by: &str) -> String {
    format!("\"{value}\" does not exist yet: make it first with {made_by}.")
}

/// One input resolved after the ones before it: the value given, checked, else what the input is
/// when nobody gives it (see [`resolve_inputs`]); a remembered input's value in its root's
/// record stands in for its default.
pub(crate) fn resolve_one(
    sources: &InputSources,
    generator: &Generator,
    given: &Given,
    before: &Values,
    name: &str,
    input: &Input,
) -> Result<String, InputStop> {
    if input.is_picks() {
        return resolve_picks(sources, generator, given, before, name).map(|(value, _)| value);
    }
    let choices = enum_choices(sources, generator, before, name, input)?;
    if input.lays_out_tables() {
        // The changes are read with the tables, which say what is wrong with them; none is a
        // value too: the tables as the rules and the record lay them out.
        return Ok(given.get(name).unwrap_or_default().to_string());
    }
    match given.get(name) {
        Some("") => given_empty(name, input, choices),
        Some(value) if input.is_root() => {
            root_model(sources, generator, name, value).map(|_| value.to_string())
        }
        Some(value) => checked(name, value, input, choices),
        None => {
            let default = match remembered_value(sources, generator, before, name, input) {
                Some(value) => Some(value),
                None => before.default_of(generator, given, name, input)?,
            };
            untold(name, input, default, choices)
        }
    }
}

/// The model of the root a root input names (`Workout`, or `catalog::Exercise` when two features
/// share the name), or why it names none: the name is shared, or the file holding the root is
/// not read as an aggregate, or no root has the name.
///
/// Example: with `Exercise` a root in `catalog` and `exercises`, `Exercise` stops with
/// `"Exercise" is a root in catalog and exercises: write catalog::Exercise or
/// exercises::Exercise.`
pub fn root_model(
    sources: &InputSources,
    generator: &Generator,
    input: &str,
    value: &str,
) -> Result<Datum, InputStop> {
    let found = aggregates_for(sources, generator)?;
    root_named(found, input, value).map(Aggregate::datum)
}

/// The aggregate a root input's value names, or why it names none (see [`root_model`]).
pub(crate) fn root_named<'f>(
    found: &'f FoundAggregates,
    input: &str,
    value: &str,
) -> Result<&'f Aggregate, InputStop> {
    found.named(value).map_err(|stop| match &stop {
        NameStop::Ambiguous { spellings } => InputStop::AmbiguousRoot {
            input: input.into(),
            spellings: spellings.clone(),
            why: name_stop_text(&stop),
        },
        NameStop::Unknown { .. } => InputStop::RootNotRead {
            input: input.into(),
            why: found
                .why_root_is_not_read(value)
                .unwrap_or_else(|| name_stop_text(&stop)),
        },
    })
}

/// The project's aggregates, read by `model.toml` (which the generator was loaded with) and
/// its tables; a project without `model.toml` stops, as does one whose files cannot be listed.
/// Read the first time they are asked for; every generator of a project is loaded with the same
/// `model.toml` and tables, so the answer holds for any of them.
pub(crate) fn aggregates_for<'s>(
    sources: &'s InputSources,
    generator: &Generator,
) -> Result<&'s FoundAggregates, InputStop> {
    sources
        .aggregates
        .get_or_init(|| {
            let conventions = generator
                .model
                .as_ref()
                .ok_or_else(|| InputStop::Template(no_model_toml_text()))?;
            find_aggregates(sources.view, sources.shapes, conventions, &generator.tables)
                .map_err(|e| InputStop::Template(format!("the project's aggregates: {e}")))
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// The root input's choices as a menu shows them, each with its label (`workouts · Workout`).
pub fn root_choices(
    sources: &InputSources,
    generator: &Generator,
) -> Result<Vec<RootChoice>, InputStop> {
    aggregates_for(sources, generator).map(|found| found.choices())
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

/// No value given: the filled default (checked as a given value is), then the only choice of a
/// menu that takes no new name, then empty when optional, else the question.
///
/// The default comes first because it is what the form shows. A menu that takes new names
/// (`allow_new`) never takes its only choice unasked: the person may mean a new one, so it asks.
///
/// Example: `feature` with `default = "{= root|plural =}"` and `root = Exercise` is `exercises`
/// even when `accounts` is the project's only feature; with no default it stops with
/// `Feature is missing`.
fn untold(
    name: &str,
    input: &Input,
    default: Option<String>,
    choices: Vec<String>,
) -> Result<String, InputStop> {
    if let Some(default) = default {
        return checked(name, &default, input, choices);
    }
    if let [only] = choices.as_slice()
        && !takes_new_names(input)
    {
        return Ok(only.clone());
    }
    if input.optional {
        return Ok(String::new());
    }
    Err(missing(name, input, choices))
}

/// Whether the input is a menu that also takes a name its choices do not have (`allow_new`).
fn takes_new_names(input: &Input) -> bool {
    matches!(
        input.kind,
        InputKind::Enum {
            allow_new: NewValues::Allowed,
            ..
        }
    )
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
    sources: &InputSources,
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
    let found = found_by_query(sources, generator, before, one_of)?;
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
    sources: &InputSources,
    generator: &Generator,
    before: &Values,
    query: &str,
) -> Result<Vec<String>, InputStop> {
    found_by_query(sources, generator, before, query).map(|found| found.values)
}

/// The choice of a generator's query whose match holds the path `here` (relative to the
/// root), its globs filled with the inputs resolved so far; `None` when no match holds it.
///
/// Example: for `src/f/*/routes.py` read as the parent folder, `src/f/billing/models.py` is
/// under the choice `billing`.
pub fn query_choice_holding_here(
    sources: &InputSources,
    generator: &Generator,
    before: &Values,
    query: &str,
    here: &Path,
) -> Result<Option<String>, InputStop> {
    if query == ROOTS {
        let found = aggregates_for(sources, generator)?;
        return Ok(found.choice_in_file(here).map(|choice| choice.value));
    }
    let found = found_by_query(sources, generator, before, query)?;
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
    sources: &InputSources,
    generator: &Generator,
    before: &Values,
    name: &str,
) -> Result<Found, InputStop> {
    if name == ROOTS {
        return found_roots(sources, generator);
    }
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
    let files = sources
        .view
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

/// What spellbook's own query `roots` finds: every aggregate's menu value, with `model.toml`'s
/// `roots` and `exclude` as the globs a stop shows when there are none. The files are left
/// empty: the root holding a file is found by the aggregate's own file instead.
fn found_roots(sources: &InputSources, generator: &Generator) -> Result<Found, InputStop> {
    let found = aggregates_for(sources, generator)?;
    let conventions = generator
        .model
        .as_ref()
        .ok_or_else(|| InputStop::Template(no_model_toml_text()))?;
    Ok(Found {
        glob: conventions.roots.text().to_string(),
        exclude: conventions
            .exclude
            .iter()
            .map(|pattern| pattern.text().to_string())
            .collect(),
        values: found
            .choices()
            .into_iter()
            .map(|choice| choice.value)
            .collect(),
        files: Vec::new(),
        value: QueryValue::Path,
    })
}
