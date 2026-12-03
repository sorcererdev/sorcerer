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

use crate::domain::aggregate::{Held, ModelParam, ModelType, Role, TargetIs};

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
    pub path: MethodPath,
}

/// Whether everything a method takes to find its part can be read where that part is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MethodPath {
    /// Its other part ids are of parts that hold the one it acts on, no part comes twice, and
    /// it takes at most one position, in a list that is clear. A method that takes no id and no
    /// position is on one path too.
    OnOnePath,
    /// Anything else: two ids of one part, ids of parts side by side, two positions, or a
    /// position whose list is not clear.
    Scattered,
}

impl MethodReach {
    /// Reads a method's reach from its parameters, with the aggregate's types (root first).
    ///
    /// A position's list is the list of the part it acts on (or of the root) named for it
    /// (`set` or `sets` counts in `sets`, as does a parameter named after the list's item
    /// type), else that part's only list. With two lists and no name to tell them apart it is
    /// not clear, and the method is scattered.
    ///
    /// Example: `log_set(entry: EntryId, reps: u32)` acts on `Entry`, counts nothing and is on
    /// one path; `move_set(from: EntryId, to: EntryId)` acts on `Entry` and is scattered.
    pub fn of(params: &[ModelParam], types: &[ModelType]) -> MethodReach {
        let parts = parts_by_id(params);
        let acts_on = deepest(&parts, types);
        let holder = acts_on
            .as_deref()
            .and_then(|name| type_named(types, name))
            .or(types.first());
        let lists: Vec<Option<String>> = params
            .iter()
            .filter(|param| param.role == Role::Position)
            .map(|param| holder.and_then(|holder| list_counted(&param.name, holder)))
            .collect();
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

/// The list of `holder` a position parameter named `param` counts in, or `None` when it is
/// not clear.
fn list_counted(param: &str, holder: &ModelType) -> Option<String> {
    let lists: Vec<&str> = holder
        .fields
        .iter()
        .filter(|field| field.held == Held::Many)
        .map(|field| field.name.as_str())
        .collect();
    let item_of = |list: &str| {
        let field = holder.fields.iter().find(|field| field.name == list);
        field.map_or("", |field| field.type_text.core.as_str())
    };
    let named = lists.iter().find(|list| {
        **list == param
            || apply_filter("plural", param).is_ok_and(|plural| plural == **list)
            || apply_filter("snake", item_of(list)).is_ok_and(|item| item == param)
    });
    match (named, lists.as_slice()) {
        (Some(list), _) => Some(list.to_string()),
        (None, [only]) => Some(only.to_string()),
        (None, _) => None,
    }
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
    match ids_reach && no_part_twice && one_clear_position {
        true => MethodPath::OnOnePath,
        false => MethodPath::Scattered,
    }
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
    found.fields.iter().any(|field| field.role == Role::Id)
}

fn type_named<'t>(types: &'t [ModelType], name: &str) -> Option<&'t ModelType> {
    types.iter().find(|found| found.name == name)
}
