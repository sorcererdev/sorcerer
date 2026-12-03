//! Paths down an aggregate: which parts with an id of their own hold a part, and how a changing
//! method finds what it acts on from its parameters. They are facts for a template that places
//! something by a part, such as a method's form beside the set it changes; the template, not
//! spellbook, decides where it goes.
//!
//! Example: in `Workout { entries: Vec<Entry> }`, `Entry { id: EntryId, sets: Vec<Set> }`,
//! `Set { reps: u32 }`, the method `remove_set(&mut self, entry: EntryId, set: usize)` acts on
//! `Entry`, its `set` counts in `Entry.sets`, and it is on one path: a template can give its
//! form the entry's id and the set's place beside each set.

use sorcerer_core::domain::name_forms::apply_filter;

use crate::domain::aggregate::{Held, ModelField, ModelParam, ModelType, Role, TargetIs};

/// How a changing method finds what it acts on, read from its parameters and the aggregate's
/// types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MethodReach {
    /// The part it acts on: of the parts whose ids it takes, the one deepest in the aggregate
    /// (the last of them on a tie). `None` when it takes no part's id: it acts on the root.
    pub acts_on: Option<String>,
    /// The list its position counts in, a field of the part it acts on (or of the root), when
    /// it takes one position and that list is clear; `None` otherwise.
    pub counts: Option<String>,
    /// Whether what it takes can all be read where the part it acts on is shown.
    pub path: MethodPath,
}

/// Whether everything a method takes to find its part can be read where that part is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MethodPath {
    /// Its other part ids are of parts that hold the one it acts on, no part comes twice, the
    /// part is not held inside an enum's variant, and it takes at most one position, in a list
    /// that is clear. A method that takes no id and no position is on one path too.
    OnOnePath,
    /// Anything else: two ids of one part, ids of parts side by side, a part inside an enum's
    /// variant, two positions, or a position whose list is not clear.
    Scattered,
}

impl MethodReach {
    /// Reads a method's reach from its parameters, with the aggregate's types (root first).
    ///
    /// A position's list is the list of the part it acts on (or of the root) named for it
    /// (`set` or `sets` counts in `sets`, as does a parameter named after the list's item
    /// type). A position of the root whose name names no list anywhere in the aggregate counts
    /// in the root's only list. Any other position's list is not clear, and the method is
    /// scattered: its form asks for the number.
    ///
    /// Example: `log_set(entry: EntryId, reps: u32)` acts on `Entry`, counts nothing and is on
    /// one path; `move_set(from: EntryId, to: EntryId)` acts on `Entry` and is scattered;
    /// `move_entry(entry: EntryId, to: usize)` is scattered too, since `to` names no list of
    /// `Entry`.
    pub fn of(params: &[ModelParam], types: &[ModelType]) -> MethodReach {
        let parts = parts_by_id(params);
        let acts_on = deepest(&parts, types);
        let lists = positions_counted(params, acts_on.as_deref(), types);
        let path = path_of(&parts, acts_on.as_deref(), &lists, types);
        let counts = match lists.as_slice() {
            [only] => only.clone(),
            _ => None,
        };
        MethodReach {
            acts_on,
            counts,
            path,
        }
    }
}

/// The parts with an id of their own that hold a type, outermost first: the root and the type
/// itself left out. These are the ids that find it from the root.
///
/// Example: with `Workout` holding `Entry` (with an id) holding `Set` (with an id) holding
/// `Weight`, `Entry` gives none, `Set` gives `["Entry"]` and `Weight` `["Entry", "Set"]`.
pub fn id_path(name: &str, types: &[ModelType]) -> Vec<String> {
    holders_of(name, types)
        .into_iter()
        .filter(|holder| has_its_own_id(holder))
        .map(|holder| holder.name.clone())
        .collect()
}

/// The names of the parts whose ids the parameters take, in order.
fn parts_by_id(params: &[ModelParam]) -> Vec<&str> {
    params
        .iter()
        .filter_map(|param| param.target.as_ref())
        .filter(|target| target.is == TargetIs::PartOfThisAggregate)
        .map(|target| target.name.as_str())
        .collect()
}

/// The deepest of the parts, the last of them on a tie; a part the walk did not reach counts
/// as the shallowest.
fn deepest(parts: &[&str], types: &[ModelType]) -> Option<String> {
    let depth = |name: &str| type_named(types, name).map_or(0, |found| found.depth);
    parts
        .iter()
        .max_by_key(|name| depth(name))
        .map(|name| name.to_string())
}

/// For each position parameter, in order, the list it counts in, a list of the part acted on
/// (of the root when it acts on no part); `None` where that is not clear.
fn positions_counted(
    params: &[ModelParam],
    acts_on: Option<&str>,
    types: &[ModelType],
) -> Vec<Option<String>> {
    let holder = acts_on
        .and_then(|name| type_named(types, name))
        .or(types.first());
    params
        .iter()
        .filter(|param| param.role == Role::Position)
        .map(|param| holder.and_then(|holder| list_counted(&param.name, holder, types)))
        .collect()
}

/// The list of `holder` a position parameter named `param` counts in: the one its name names,
/// else, for the root, its only list when the name names no list anywhere in the aggregate (an
/// enum's variants included); `None` when it is not clear.
///
/// Example: with `Workout { entries: Vec<Entry> }` and `Entry { id, sets: Vec<Set> }`,
/// `position` of the root counts in `entries`, `set` of the root in nothing (it names
/// `Entry.sets`), and `to` of `Entry` in nothing.
fn list_counted(param: &str, holder: &ModelType, types: &[ModelType]) -> Option<String> {
    let lists = lists_of(holder);
    let named = lists.iter().find(|list| names_the_list(param, list));
    let names_a_list_anywhere = || {
        types
            .iter()
            .flat_map(lists_of)
            .any(|list| names_the_list(param, list))
    };
    let only_list_is_meant = holder.depth == 0 && !names_a_list_anywhere();
    match (named, lists.as_slice()) {
        (Some(list), _) => Some(list.name.clone()),
        (None, [only]) if only_list_is_meant => Some(only.name.clone()),
        _ => None,
    }
}

/// A type's lists, an enum's variants' included, in written order.
fn lists_of(model_type: &ModelType) -> Vec<&ModelField> {
    model_type
        .fields_and_variant_fields()
        .filter(|field| field.held == Held::Many)
        .collect()
}

/// Whether a position parameter's name names the list: its name, its name made plural, or
/// the list's item type in snake case (`set` names `sets` and `rounds: Vec<Set>`).
fn names_the_list(param: &str, list: &ModelField) -> bool {
    list.name == param
        || apply_filter("plural", param).is_ok_and(|plural| plural == list.name)
        || apply_filter("snake", &list.type_text.core).is_ok_and(|item| item == param)
}

/// Whether the parts' ids and the positions (each by the list it counts in) all lie on one path
/// down to the part acted on.
fn path_of(
    parts: &[&str],
    acts_on: Option<&str>,
    lists: &[Option<String>],
    types: &[ModelType],
) -> MethodPath {
    let reachable: Vec<String> = match acts_on {
        Some(part) => [holder_names(part, types), vec![part.to_string()]].concat(),
        None => Vec::new(),
    };
    let ids_reach = parts
        .iter()
        .all(|part| reachable.iter().any(|name| name == part));
    let no_part_twice = parts
        .iter()
        .enumerate()
        .all(|(at, part)| !parts[..at].contains(part));
    let one_clear_position = match lists {
        [] => true,
        [list] => list.is_some(),
        _ => false,
    };
    let shown_with_its_holders = !acts_on.is_some_and(|part| is_inside_a_variant(part, types));
    match ids_reach && no_part_twice && one_clear_position && shown_with_its_holders {
        true => MethodPath::OnOnePath,
        false => MethodPath::Scattered,
    }
}

/// Whether a type is held, at some depth, by a field of an enum's variant. A template draws an
/// enum's variant by its name only, so a form for such a part has no place.
///
/// Example: `Plate`, in `enum Load { Bodyweight, Added { plates: Vec<Plate> } }`, is.
fn is_inside_a_variant(name: &str, types: &[ModelType]) -> bool {
    let Some((parent, field)) = type_named(types, name).and_then(|found| found.parent.as_ref())
    else {
        return false;
    };
    let held_by_a_variant = type_named(types, parent).is_some_and(|holder| {
        holder
            .variant_fields()
            .any(|variant_field| &variant_field.name == field)
    });
    held_by_a_variant || is_inside_a_variant(parent, types)
}

/// The names of the parts that hold a type, outermost first, the root left out.
fn holder_names(name: &str, types: &[ModelType]) -> Vec<String> {
    holders_of(name, types)
        .into_iter()
        .map(|holder| holder.name.clone())
        .collect()
}

/// The types that hold a type, outermost first, the root and the type itself left out. Each
/// type is held where the walk first reached it.
fn holders_of<'t>(name: &str, types: &'t [ModelType]) -> Vec<&'t ModelType> {
    let parent = type_named(types, name)
        .and_then(|found| found.parent.as_ref())
        .and_then(|(parent, _)| type_named(types, parent))
        .filter(|parent| parent.depth > 0);
    match parent {
        Some(parent) => [holders_of(&parent.name, types), vec![parent]].concat(),
        None => Vec::new(),
    }
}

fn has_its_own_id(found: &ModelType) -> bool {
    found
        .fields_and_variant_fields()
        .any(|field| field.role == Role::Id)
}

fn type_named<'t>(types: &'t [ModelType], name: &str) -> Option<&'t ModelType> {
    types.iter().find(|found| found.name == name)
}
