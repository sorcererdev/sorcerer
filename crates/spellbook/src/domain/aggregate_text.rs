//! The "what I read" screen (design §6.2) and the sentences that say why a file is not an
//! aggregate. The command line, the editor's float and VS Code's message all show these lines.

use sorcerer_core::domain::paths::forward_slashes;

use crate::domain::aggregate::{
    Aggregate, ConstructorRead, Held, ModelField, ModelForm, ModelMethod, ModelType,
    NotAnAggregate, Presence, Role, SharedTarget, Stored, TargetFound, joined,
};
use crate::domain::file_shape::VariantData;

/// The width of the screen's first column (`Root`), and of the labels under it (`fields`).
const HEAD_WIDTH: usize = 12;
const LABEL_WIDTH: usize = 10;
/// The width of a label inside an owned type (`owns`, `refers`).
const NESTED_LABEL_WIDTH: usize = 7;

/// The screen of what was read in an aggregate: its root and file, its own values, its owner,
/// its constructor (when `model.toml` names one), what it owns (each owned type's own values,
/// owns and references under it), the references the root holds, and its changing methods,
/// one per line, each with the errors it refuses with and `· used by update` on the edit method
/// (`model.toml`'s `edit`: the one the update use case and the edit page call).
///
/// Example, for design §6.1's file:
///
/// ```text
/// Root        Workout                 src/features/workouts/domain/workout.rs
///   fields    performed_on: time::Date, notes: Option<String>
///   owner     owner → User
///   constructor new(owner, performed_on, notes)
///   owns      entries: many Entry (ordered)
///               refers exercise → Exercise   (exercises · shared · not generated yet)
///               owns   sets: many Set (ordered)
///                 fields reps: u32, weight: f64
///   methods   add_entry(exercise)
///             log_set(entry, reps, weight) · refuses NoSuchEntry, BadReps
///             edit(performed_on, notes) · used by update
/// ```
pub fn read_back_text(aggregate: &Aggregate) -> Vec<String> {
    let root = aggregate.root();
    [
        vec![head_line(aggregate)],
        vec![root_line("fields", &values_text(root))],
        vec![root_line("owner", &owner_text(aggregate))],
        constructor_line(&aggregate.constructor)
            .into_iter()
            .collect(),
        held_lines(aggregate, root),
        method_lines(aggregate),
    ]
    .concat()
}

/// The screen, then `problems:` and each problem indented under it when there are any: what
/// the command line prints and what VS Code shows.
pub fn read_back_with_problems(aggregate: &Aggregate) -> Vec<String> {
    let problems = problem_lines(aggregate);
    let under: Vec<String> = match problems.is_empty() {
        true => Vec::new(),
        false => [
            vec!["problems:".to_string()],
            problems.iter().map(|line| format!("  {line}")).collect(),
        ]
        .concat(),
    };
    [read_back_text(aggregate), under].concat()
}

/// What a command that reads the model says in a project without `model.toml`.
pub fn no_model_toml_text() -> String {
    "this project has no .sorcerer/spellbook/model.toml: the pack declares where aggregates live"
        .into()
}

/// One line per problem: where it is, then why.
///
/// Example: `Plan.entries: write Vec<Entry>: an empty list already says there are none`, or
/// `Entry: Entry has no from_parts: generated code cannot rebuild it` for a whole type.
pub fn problem_lines(aggregate: &Aggregate) -> Vec<String> {
    aggregate
        .problems
        .iter()
        .map(|problem| match problem.field.is_empty() {
            true => format!("{}: {}", problem.type_name, problem.why),
            false => format!("{}.{}: {}", problem.type_name, problem.field, problem.why),
        })
        .collect()
}

/// Why a file is not read as an aggregate, as one sentence.
///
/// Example: a file with `Workout` and `Plan` both holding their own id gives
/// "holds two roots, Workout and Plan: keep one aggregate per file".
pub fn not_an_aggregate_text(why: &NotAnAggregate) -> String {
    match why {
        NotAnAggregate::NoRoot {
            expected_root,
            expected_id,
        } => format!(
            "no public struct has a field of its own id type ({expected_id} for {expected_root})"
        ),
        NotAnAggregate::TwoRoots { names } => format!(
            "holds {} roots, {}: keep one aggregate per file",
            count_word(names.len()),
            joined(names, "and")
        ),
        NotAnAggregate::Generic { name } => format!(
            "{name} is generic: a root cannot have generic parameters, since what they are cannot be read"
        ),
        NotAnAggregate::SameRootInFeature { name, other_file } => format!(
            "{name} is also the root of {}, in the same feature: keep one",
            forward_slashes(other_file)
        ),
        NotAnAggregate::NoShapes => {
            "spellbook cannot read types in this file's language (it has no queries/shapes.scm and [shape] table)".into()
        }
        NotAnAggregate::NotUnderRoots { roots } => {
            format!("it is not where aggregates live (model.toml roots = \"{roots}\")")
        }
        NotAnAggregate::Excluded { pattern } => format!("model.toml excludes it (\"{pattern}\")"),
        NotAnAggregate::Unreadable { why } => format!("it cannot be read: {why}"),
    }
}

fn count_word(count: usize) -> String {
    match count {
        2 => "two".into(),
        3 => "three".into(),
        other => other.to_string(),
    }
}

fn head_line(aggregate: &Aggregate) -> String {
    format!(
        "{:<HEAD_WIDTH$}{:<23} {}",
        "Root",
        aggregate.name,
        forward_slashes(&aggregate.file)
    )
}

fn root_line(label: &str, text: &str) -> String {
    format!("  {label:<LABEL_WIDTH$}{text}")
}

/// A line inside an owned type at this depth (1 for a type the root's fields reach).
fn nested_line(depth: usize, label: &str, text: &str) -> String {
    let indent = " ".repeat(HEAD_WIDTH + 2 * depth);
    format!("{indent}{label:<NESTED_LABEL_WIDTH$}{text}")
}

/// The root's values as written: `performed_on: time::Date, notes: Option<String>`.
fn values_text(root: &ModelType) -> String {
    let values = values_of(root);
    match values.is_empty() {
        true => "(none)".into(),
        false => values.join(", "),
    }
}

/// A type's values, each as written: `["reps: u32", "weight: f64"]`.
fn values_of(model_type: &ModelType) -> Vec<String> {
    model_type
        .fields
        .iter()
        .filter(|field| field.role == Role::Value)
        .map(|field| format!("{}: {}", field.name, field.type_text.written))
        .collect()
}

fn owner_text(aggregate: &Aggregate) -> String {
    match &aggregate.owner {
        Some(owner) if owner.presence == Presence::Optional => format!(
            "{} → {} (owner is optional: rows without one are not shown to anyone)",
            owner.field, owner.refers_to
        ),
        Some(owner) => format!("{} → {}", owner.field, owner.refers_to),
        None => "none (shared)".into(),
    }
}

/// The root's owned and referred fields in written order, an enum's variants' fields included,
/// each owned type's own lines under the holder that first reached it.
fn held_lines(aggregate: &Aggregate, holder: &ModelType) -> Vec<String> {
    holder
        .fields_and_variant_fields()
        .flat_map(|field| match field.role {
            Role::Owned => {
                let line = line_at(holder.depth, "owns", &owned_text(aggregate, field));
                let inside = owned_type(aggregate, holder, field)
                    .map(|owned| inside_lines(aggregate, owned))
                    .unwrap_or_default();
                [vec![line], inside].concat()
            }
            Role::Reference => vec![line_at(holder.depth, "refers", &reference_text(field))],
            _ => Vec::new(),
        })
        .collect()
}

/// The lines under an owned type: its own values (`fields reps: u32, weight: f64`) when it has
/// any, then what it owns and refers to.
fn inside_lines(aggregate: &Aggregate, owned: &ModelType) -> Vec<String> {
    let values = values_of(owned);
    let fields =
        (!values.is_empty()).then(|| nested_line(owned.depth, "fields", &values.join(", ")));
    [fields.into_iter().collect(), held_lines(aggregate, owned)].concat()
}

/// A line about a field of a type at this depth: a root line for the root's own fields.
fn line_at(holder_depth: usize, label: &str, text: &str) -> String {
    match holder_depth {
        0 => root_line(label, text),
        depth => nested_line(depth, label, text),
    }
}

/// The owned type a field reaches when this holder is the one that first reached it.
fn owned_type<'a>(
    aggregate: &'a Aggregate,
    holder: &ModelType,
    field: &ModelField,
) -> Option<&'a ModelType> {
    aggregate
        .types
        .iter()
        .find(|owned| owned.parent.as_ref() == Some(&(holder.name.clone(), field.name.clone())))
}

/// `entries: many Entry (ordered)`, `best: optional Entry`, `unit: one of Kg, Lb`.
fn owned_text(aggregate: &Aggregate, field: &ModelField) -> String {
    let core = &field.type_text.core;
    let variants = aggregate
        .types
        .iter()
        .find(|owned| &owned.name == core)
        .and_then(|owned| match &owned.form {
            ModelForm::Enum(variants) => Some(variants),
            ModelForm::Struct => None,
        });
    let optional = match field.presence {
        Presence::Optional => "optional ",
        Presence::Always => "",
    };
    match (variants, field.held) {
        (Some(variants), _) => {
            let names: Vec<String> = variants
                .iter()
                .map(|variant| match variant.data {
                    VariantData::Fields => format!("{}(…)", variant.name),
                    VariantData::None => variant.name.clone(),
                })
                .collect();
            format!("{}: {optional}one of {}", field.name, names.join(", "))
        }
        (None, Held::Many) => format!("{}: many {core} (ordered)", field.name),
        (None, Held::One) => format!("{}: {optional}{core}", field.name),
    }
}

/// `exercise → Exercise   (exercises · not generated yet)`.
fn reference_text(field: &ModelField) -> String {
    let Some(target) = &field.target else {
        return field.name.clone();
    };
    let optional = match field.presence {
        Presence::Optional => "optional ",
        Presence::Always => "",
    };
    let sharing = match target.shared {
        SharedTarget::Yes => " · shared",
        SharedTarget::No => " · one person's",
        SharedTarget::Unknown => "",
    };
    let where_found = match (&target.found, target.stored) {
        (TargetFound::In(feature), Stored::Yes) => format!("{feature}{sharing}"),
        (TargetFound::In(feature), Stored::NotYet) => {
            format!("{feature}{sharing} · not generated yet")
        }
        (TargetFound::InSeveral(features), _) => {
            format!("ambiguous: {}", joined(features, "or"))
        }
        (TargetFound::NotWritten, _) => "not written yet".into(),
    };
    format!(
        "{} → {optional}{}   ({where_found})",
        field.name, target.name
    )
}

/// `  constructor new(owner, performed_on, notes)`, or `  no constructor new: create is left
/// out`; no line when `model.toml` names no constructor.
fn constructor_line(constructor: &ConstructorRead) -> Option<String> {
    match constructor {
        ConstructorRead::NotLookedFor => None,
        ConstructorRead::Missing { name } => {
            Some(format!("  no constructor {name}: create is left out"))
        }
        ConstructorRead::Found(found) => {
            let params: Vec<&str> = found
                .params
                .iter()
                .map(|param| param.name.as_str())
                .collect();
            Some(format!(
                "  constructor {}({})",
                found.name,
                params.join(", ")
            ))
        }
    }
}

/// The `methods` label beside the first method, each other method under it; `(none)` when
/// there are none.
fn method_lines(aggregate: &Aggregate) -> Vec<String> {
    let methods: Vec<String> = aggregate
        .methods
        .iter()
        .map(|method| method_text(method, aggregate.edit.as_deref()))
        .collect();
    match methods.split_first() {
        None => vec![root_line("methods", "(none)")],
        Some((first, rest)) => [root_line("methods", first)]
            .into_iter()
            .chain(rest.iter().map(|method| root_line("", method)))
            .collect(),
    }
}

/// `log_set(entry, reps, weight) · refuses NoSuchEntry, BadReps`, `edit(performed_on, notes)
/// · used by update`.
fn method_text(method: &ModelMethod, edit: Option<&str>) -> String {
    let params: Vec<&str> = method
        .params
        .iter()
        .map(|param| param.name.as_str())
        .collect();
    let variants: Vec<&str> = method
        .error_variants
        .iter()
        .map(|variant| variant.name.as_str())
        .collect();
    let refuses = match variants.is_empty() {
        true => String::new(),
        false => format!(" · refuses {}", variants.join(", ")),
    };
    let is_edit = match edit == Some(method.name.as_str()) {
        true => " · used by update",
        false => "",
    };
    format!("{}({}){refuses}{is_edit}", method.name, params.join(", "))
}
