//! An aggregate read from one file's shape by the pack's model conventions: its root, the types
//! it owns, the roots it refers to, its owner and its changing methods. Nothing is annotated:
//! where a type is and what its name says decide what it is.
//!
//! - **Root:** the one public struct with a field of its own id type (`id: WorkoutId`).
//! - **Owned:** a type in the root's file reached from the root's fields; in the `many` wrapper
//!   it is many and ordered, plain or in `optional` it is one.
//! - **Reference:** a type whose name follows `reference` (`ExerciseId`), naming another root.
//! - **Owner:** the root's field of the `owner` type; with none the root is shared.
//! - **Changing methods:** the root's public methods whose receiver changes it, or consumes it
//!   and gives itself back (bare or as a result's value).
//!
//! A field is tested in this order: its type's own id, the owner, a kind, an owned type, a
//! reference. So `UserId` is the owner, not a reference. A field that passes none is not
//! understood: it is listed as a problem, and the file is still an aggregate.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use sorcerer_core::domain::name_forms::apply_filter;
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::domain::template_blocks::Datum;
use sorcerer_core::domain::templates::fill;

use crate::domain::file_shape::{
    FileShape, GenericArgs, Generics, MethodShape, Receiver, ShapeWords, TypeForm, TypeShape,
    TypeText, VariantData, Visibility, Wrapper,
};
use crate::domain::model_conventions::ModelConventions;
use crate::domain::tables::Rows;

/// One aggregate, read from its file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aggregate {
    /// The root's name.
    pub name: String,
    /// The feature folder the file is in (the `{feature}` of `roots`).
    pub feature: String,
    pub file: PathBuf,
    /// The root's own id type.
    pub id: String,
    /// The root's owner field; `None` when the root is shared.
    pub owner: Option<Owner>,
    /// The root first, then each owned type in the order the fields reach it.
    pub types: Vec<ModelType>,
    /// The root's public changing methods, in file order.
    pub methods: Vec<ModelMethod>,
    pub problems: Vec<ModelProblem>,
}

/// The field that makes a root one person's, and what its type refers to.
///
/// Example: `owner: UserId` with `reference = "{= target =}Id"` is the field `owner` referring
/// to `User`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    pub field: String,
    pub refers_to: String,
}

/// The root or one owned type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelType {
    pub name: String,
    /// The type and field that first reach it; `None` for the root.
    pub parent: Option<(String, String)>,
    pub held: Held,
    pub presence: Presence,
    /// 0 for the root, 1 for a type its fields reach, and so on.
    pub depth: usize,
    pub form: ModelForm,
    /// Every field in written order (none for an enum).
    pub fields: Vec<ModelField>,
}

/// How many of a value its holder has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    One,
    /// An ordered list (the language's `many` wrapper).
    Many,
}

/// Whether a value may be absent (the language's `optional` wrapper).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    Always,
    Optional,
}

/// A struct with fields, or an enum with its variants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelForm {
    Struct,
    Enum(Vec<(String, VariantData)>),
}

/// One field and what it was read as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelField {
    pub name: String,
    pub role: Role,
    /// The kinds table's key, for a value; empty otherwise.
    pub kind: String,
    pub type_text: TypeText,
    /// The root a reference names; `None` for any other role.
    pub target: Option<Target>,
    pub held: Held,
    pub presence: Presence,
}

/// What a field (or a method's parameter) was read as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The type's own id.
    Id,
    /// The owner type.
    Owner,
    /// A kind from the kinds table.
    Value,
    /// Another root's id.
    Reference,
    /// A type in the root's file.
    Owned,
    /// None of these: listed among the problems.
    Unknown,
}

/// The root a reference names, and where it was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub name: String,
    pub found: TargetFound,
    pub stored: Stored,
}

/// Where a reference's root is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetFound {
    /// In this feature.
    In(String),
    /// A root of that name is in each of these features, and the type does not say which.
    InSeveral(Vec<String>),
    /// No root of that name has been written yet.
    NotWritten,
}

/// Whether the referred root's repository exists (`model.toml`'s `stored`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stored {
    Yes,
    NotYet,
}

/// One public changing method of the root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelMethod {
    pub name: String,
    /// [`Receiver::Changes`] or [`Receiver::Consumes`].
    pub receiver: Receiver,
    pub params: Vec<ModelParam>,
    /// The return type as written; empty when none is.
    pub returns: String,
    /// The error type when the method returns the language's result; empty otherwise.
    pub error: String,
}

/// One parameter of a changing method, read as a field is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelParam {
    pub name: String,
    pub role: Role,
    pub kind: String,
    pub type_text: TypeText,
}

/// Something read that a step needing it would stop at.
///
/// Example: `{ type_name: "Plan", field: "entries", why: "write Vec<Entry>: an empty list
/// already says there are none" }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelProblem {
    pub type_name: String,
    /// The field or method it is about; empty when it is about the whole type.
    pub field: String,
    pub why: String,
}

/// Why a file is not read as an aggregate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotAnAggregate {
    /// No public struct has a field of its own id type; the file's name suggests which.
    NoRoot {
        expected_root: String,
        expected_id: String,
    },
    /// More than one public struct has a field of its own id type.
    TwoRoots { names: Vec<String> },
    /// The only root declares generic parameters.
    Generic { name: String },
    /// Another file of the same feature has a root of this name, so no name chooses one.
    SameRootInFeature { name: String, other_file: PathBuf },
    /// The file's language has no shape captures or `[shape]` table.
    NoShapes,
    /// `roots` does not match the path.
    NotUnderRoots { roots: String },
    /// `roots` matches it, but one of `exclude` does too.
    Excluded { pattern: String },
    /// The file could not be read.
    Unreadable { why: String },
}

/// Every root by name, with the features it is a root in (sorted): what references resolve
/// against.
///
/// Example: `Exercise` a root in `catalog` and `exercises` is `{ Exercise: [catalog, exercises] }`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RootIndex(BTreeMap<String, Vec<String>>);

impl RootIndex {
    /// The index of these roots, each a name and the feature it is in.
    pub fn of(roots: impl IntoIterator<Item = (String, String)>) -> RootIndex {
        let mut index: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (name, feature) in roots {
            index.entry(name).or_default().push(feature);
        }
        index.values_mut().for_each(|features| {
            features.sort();
            features.dedup();
        });
        RootIndex(index)
    }

    /// The features a root of this name is in; none when there is no such root.
    pub fn features_of(&self, name: &str) -> &[String] {
        self.0.get(name).map(Vec::as_slice).unwrap_or_default()
    }
}

/// What reading an aggregate needs beside its file's shape: the conventions, the kinds table,
/// every root of the project, and whether a file exists (for `stored`).
pub struct ModelRules<'a> {
    pub conventions: &'a ModelConventions,
    pub kinds: &'a Rows,
    pub roots: &'a RootIndex,
    pub is_file: &'a dyn Fn(&Path) -> bool,
}

/// The one root of a file's shape: the public, non-generic struct with a field of its own id
/// type that no other type in the file reaches. A type the root's fields reach may have its own
/// id too (a child addressed by its id); it is owned, not a second root.
///
/// Example: in `workout.rs` with no such struct, the answer is
/// `NoRoot { expected_root: "Workout", expected_id: "WorkoutId" }`; with `Workout { id:
/// WorkoutId, entries: Vec<Entry> }` and `Entry { id: EntryId }`, the root is `Workout`.
pub fn root_of<'s>(
    file: &Path,
    shape: &'s FileShape,
    conventions: &ModelConventions,
) -> Result<&'s TypeShape, NotAnAggregate> {
    let with_own_id: Vec<&TypeShape> = shape
        .types
        .iter()
        .filter(|found| has_its_own_id(found, conventions))
        .collect();
    let unreached: Vec<&TypeShape> = with_own_id
        .iter()
        .copied()
        .filter(|found| !is_reached_from_another(shape, &found.name))
        .collect();
    // Types that all reach each other leave none unreached: each then counts as a root.
    let candidates = match unreached.is_empty() {
        true => with_own_id,
        false => unreached,
    };
    let plain: Vec<&TypeShape> = candidates
        .iter()
        .copied()
        .filter(|found| found.generic == Generics::None)
        .collect();
    match (plain.as_slice(), candidates.first()) {
        ([one], _) => Ok(one),
        ([], Some(generic)) => Err(NotAnAggregate::Generic {
            name: generic.name.clone(),
        }),
        ([], None) => Err(no_root(file, conventions)),
        (several, _) => Err(NotAnAggregate::TwoRoots {
            names: several.iter().map(|found| found.name.clone()).collect(),
        }),
    }
}

fn has_its_own_id(found: &TypeShape, conventions: &ModelConventions) -> bool {
    let own_id = conventions.id.written(&found.name);
    let TypeForm::Struct(fields) = &found.form else {
        return false;
    };
    found.public == Visibility::Public
        && fields
            .iter()
            .any(|field| field.type_text.wrappers.is_empty() && field.type_text.core == own_id)
}

/// Whether a field of a type other than the named one holds the named type, in any wrapper.
fn is_reached_from_another(shape: &FileShape, name: &str) -> bool {
    shape
        .types
        .iter()
        .filter(|holder| holder.name != name)
        .any(|holder| match &holder.form {
            TypeForm::Struct(fields) => fields.iter().any(|field| field.type_text.core == name),
            TypeForm::Enum(_) => false,
        })
}

/// The root a file's name suggests, for the sentence that says none was found.
fn no_root(file: &Path, conventions: &ModelConventions) -> NotAnAggregate {
    let stem = file
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let expected_root = apply_filter("pascal", &stem).unwrap_or(stem);
    NotAnAggregate::NoRoot {
        expected_id: conventions.id.written(&expected_root),
        expected_root,
    }
}

impl Aggregate {
    /// Reads the aggregate of a file in a feature from the file's shape.
    ///
    /// Example: design §6.1's `workout.rs` reads as the root `Workout`, owned by `owner`, owning
    /// `Entry`, `Set`, `Weight` and `Unit`, referring to `Exercise`, with the changing methods
    /// `add_entry` and `log_set`.
    pub fn read(
        file: &Path,
        feature: &str,
        shape: &FileShape,
        rules: &ModelRules,
    ) -> Result<Aggregate, NotAnAggregate> {
        let root = root_of(file, shape, rules.conventions)?;
        let reader = Reader::new(shape, feature, rules);
        let walk = reader.walk_owned(root);
        let (methods, method_problems) = reader.changing_methods(root);
        Ok(Aggregate {
            name: root.name.clone(),
            feature: feature.to_string(),
            file: file.to_path_buf(),
            id: rules.conventions.id.written(&root.name),
            owner: reader.owner_of(&walk.types[0]),
            types: walk.types,
            methods,
            problems: [walk.problems, method_problems].concat(),
        })
    }

    /// The root's own type: the first of `types`.
    pub fn root(&self) -> &ModelType {
        &self.types[0]
    }

    /// Every reference at any depth, each with the type it is in.
    pub fn all_references(&self) -> Vec<(&ModelType, &ModelField)> {
        self.types
            .iter()
            .flat_map(|found| {
                found
                    .fields
                    .iter()
                    .filter(|field| field.role == Role::Reference)
                    .map(move |field| (found, field))
            })
            .collect()
    }

    /// The model as a template reads it: a record of the root's name, feature, file, id, owner,
    /// `shared`, its `types` (root first, each with `parent`, `fields`, `values`, `owns`,
    /// `references`), the root's own `fields`, `values`, `owns` and `references`,
    /// `all_references` (each with `in`), `methods` and `problems`.
    ///
    /// Example: `{= for t in root.types =}{= t.name =} {= end =}` over the design example writes
    /// `Workout Entry Set Weight Unit `.
    pub fn datum(&self) -> Datum {
        let root = type_datum(self.root());
        let root_part = |part: &str| match &root {
            Datum::Record(entries) => entries.get(part).cloned().unwrap_or(Datum::List(vec![])),
            _ => Datum::List(vec![]),
        };
        let all_references = self
            .all_references()
            .into_iter()
            .map(|(found, field)| with_entry(field_datum(field), "in", text(&found.name)))
            .collect();
        record([
            ("name", text(&self.name)),
            ("feature", text(&self.feature)),
            ("file", text(&forward_slashes(&self.file))),
            ("id", text(&self.id)),
            (
                "owner",
                text(self.owner.as_ref().map_or("", |owner| owner.field.as_str())),
            ),
            ("shared", Datum::Flag(self.owner.is_none())),
            (
                "types",
                Datum::List(self.types.iter().map(type_datum).collect()),
            ),
            ("fields", root_part("fields")),
            ("values", root_part("values")),
            ("owns", root_part("owns")),
            ("references", root_part("references")),
            ("all_references", Datum::List(all_references)),
            (
                "methods",
                Datum::List(self.methods.iter().map(method_datum).collect()),
            ),
            (
                "problems",
                Datum::List(self.problems.iter().map(problem_datum).collect()),
            ),
        ])
    }

    /// The model as JSON, the same shape as [`Aggregate::datum`]: text is a string, a flag a
    /// boolean, a list an array, a record an object.
    pub fn json(&self) -> serde_json::Value {
        datum_json(&self.datum())
    }
}

/// The owned types found so far while walking from the root, and the problems met.
struct Walk {
    types: Vec<ModelType>,
    problems: Vec<ModelProblem>,
}

impl Walk {
    /// The walk with these types and problems added after the ones it has.
    fn with(self, types: Vec<ModelType>, problems: Vec<ModelProblem>) -> Walk {
        Walk {
            types: [self.types, types].concat(),
            problems: [self.problems, problems].concat(),
        }
    }
}

/// Where a type is reached from, while walking.
struct Reached<'s> {
    shape: &'s TypeShape,
    parent: Option<(String, String)>,
    held: Held,
    presence: Presence,
    depth: usize,
}

/// One file's shape and the rules, reading its fields, types and methods.
struct Reader<'r> {
    shape: &'r FileShape,
    /// The feature the file is in.
    feature: &'r str,
    rules: &'r ModelRules<'r>,
    words: &'r ShapeWords,
    kinds: KindIndex,
}

/// What a field's or parameter's type was read as, and the problem when it was not understood.
struct TypeReading {
    role: Role,
    kind: String,
    target: Option<Target>,
    held: Held,
    presence: Presence,
    problem: Option<String>,
}

impl<'r> Reader<'r> {
    fn new(shape: &'r FileShape, feature: &'r str, rules: &'r ModelRules<'r>) -> Reader<'r> {
        Reader {
            shape,
            feature,
            rules,
            words: &shape.words,
            kinds: KindIndex::of(rules.kinds, rules.conventions, &shape.words),
        }
    }

    /// The root and every owned type, walking depth first from the root's fields, with the
    /// problems of their fields and of their rebuilding.
    fn walk_owned(&self, root: &TypeShape) -> Walk {
        let start = Reached {
            shape: root,
            parent: None,
            held: Held::One,
            presence: Presence::Always,
            depth: 0,
        };
        let empty = Walk {
            types: Vec::new(),
            problems: Vec::new(),
        };
        self.visit(start, &[], empty)
    }

    /// Adds a reached type, then visits each owned type its fields reach that is not yet in the
    /// walk. `above` is the types between the root and this one.
    fn visit(&self, reached: Reached<'_>, above: &[&str], walk: Walk) -> Walk {
        let (model_type, problems) = self.model_type(&reached);
        let owned: Vec<ModelField> = model_type
            .fields
            .iter()
            .filter(|field| field.role == Role::Owned)
            .cloned()
            .collect();
        let path: Vec<&str> = above
            .iter()
            .copied()
            .chain([reached.shape.name.as_str()])
            .collect();
        let walk = walk.with(vec![model_type], problems);
        owned.iter().fold(walk, |walk, field| {
            self.follow(&reached, field, &path, walk)
        })
    }

    /// Visits the type an owned field reaches, unless the walk already has it, or it is one of
    /// the types on the path to its holder (a problem: it would hold itself).
    fn follow(&self, holder: &Reached<'_>, field: &ModelField, path: &[&str], walk: Walk) -> Walk {
        let core = field.type_text.core.as_str();
        if path.contains(&core) {
            let problem = self.problem(&holder.shape.name, &field.name, holds_back_text(core));
            return walk.with(Vec::new(), vec![problem]);
        }
        let already_read = walk.types.iter().any(|known| known.name == core);
        let shape = match (already_read, self.type_named(core)) {
            (false, Some(shape)) => shape,
            _ => return walk,
        };
        let next = Reached {
            shape,
            parent: Some((holder.shape.name.clone(), field.name.clone())),
            held: field.held,
            presence: field.presence,
            depth: holder.depth + 1,
        };
        self.visit(next, path, walk)
    }

    /// One reached type read: its fields and the problems of its fields, its generics and its
    /// rebuilding.
    fn model_type(&self, reached: &Reached<'_>) -> (ModelType, Vec<ModelProblem>) {
        let shape = reached.shape;
        let (form, fields, field_problems) = match &shape.form {
            TypeForm::Enum(variants) => (
                ModelForm::Enum(
                    variants
                        .iter()
                        .map(|variant| (variant.name.clone(), variant.data))
                        .collect(),
                ),
                Vec::new(),
                Vec::new(),
            ),
            TypeForm::Struct(fields) => {
                let read: Vec<(ModelField, Option<String>)> = fields
                    .iter()
                    .map(|field| self.field(shape, &field.name, &field.type_text))
                    .collect();
                let problems = read
                    .iter()
                    .filter_map(|(field, why)| {
                        Some(self.problem(&shape.name, &field.name, why.clone()?))
                    })
                    .collect();
                let fields = read.into_iter().map(|(field, _)| field).collect();
                (ModelForm::Struct, fields, problems)
            }
        };
        let model_type = ModelType {
            name: shape.name.clone(),
            parent: reached.parent.clone(),
            held: reached.held,
            presence: reached.presence,
            depth: reached.depth,
            form,
            fields,
        };
        let problems = [field_problems, self.type_problems(reached)].concat();
        (model_type, problems)
    }

    /// The problems of a type as a whole: an owned type with generics, a struct without the
    /// function generated code rebuilds it with.
    fn type_problems(&self, reached: &Reached<'_>) -> Vec<ModelProblem> {
        let shape = reached.shape;
        let generic = (reached.depth > 0 && shape.generic == Generics::Declared)
            .then(|| self.problem(&shape.name, "", owned_generic_text(&shape.name)));
        let cannot_rebuild = match (&self.rules.conventions.rebuild, &shape.form) {
            (Some(rebuild), TypeForm::Struct(_))
                if !shape.methods.iter().any(|method| &method.name == rebuild) =>
            {
                Some(self.problem(&shape.name, "", cannot_rebuild_text(&shape.name, rebuild)))
            }
            _ => None,
        };
        generic.into_iter().chain(cannot_rebuild).collect()
    }

    fn field(
        &self,
        holder: &TypeShape,
        name: &str,
        type_text: &TypeText,
    ) -> (ModelField, Option<String>) {
        let reading = self.type_reading(holder, type_text);
        let field = ModelField {
            name: name.to_string(),
            role: reading.role,
            kind: reading.kind,
            type_text: type_text.clone(),
            target: reading.target,
            held: reading.held,
            presence: reading.presence,
        };
        (field, reading.problem)
    }

    /// What a type is to its holder: first its wrappers, then, in order, the holder's own id,
    /// the owner, a kind, a type in the file, a reference. An id newtype written in the file
    /// (`pub struct WorkoutId(Uuid);`) is never owned: held by another type, it is a reference
    /// to the type it identifies.
    fn type_reading(&self, holder: &TypeShape, type_text: &TypeText) -> TypeReading {
        let (held, presence) = match self.wrapping(type_text) {
            Ok(wrapping) => wrapping,
            Err(why) => return unknown(Held::One, Presence::Always, why),
        };
        let core = type_text.core.as_str();
        let plain = type_text.wrappers.is_empty();
        let conventions = self.rules.conventions;
        let reading = |role: Role, kind: &str| TypeReading {
            role,
            kind: kind.to_string(),
            target: None,
            held,
            presence,
            problem: None,
        };
        if plain && core == conventions.id.written(&holder.name) {
            return reading(Role::Id, "");
        }
        if plain && self.is_owner(core) {
            return reading(Role::Owner, "");
        }
        if let Some(kind) = self.kinds.kind_of(core) {
            return reading(Role::Value, kind);
        }
        if self.type_named(core).is_some() && !self.is_id_of_a_type_here(core) {
            return reading(Role::Owned, "");
        }
        if let Some(target) = conventions.reference.matched(core) {
            return self.reference_reading(type_text, &target, held, presence);
        }
        let why = match self.shape.nested.iter().any(|nested| nested == core) {
            true => inside_a_module_text(core),
            false => not_understood_text(core, &conventions.reference.written("…")),
        };
        unknown(held, presence, why)
    }

    /// How many and whether optional, from the wrappers; the sentence when they cannot be read.
    fn wrapping(&self, type_text: &TypeText) -> Result<(Held, Presence), String> {
        if type_text.generic_args == GenericArgs::Unknown {
            return Err(generic_arguments_text(&type_text.written));
        }
        let core = &type_text.core;
        match type_text.wrappers.as_slice() {
            [] => Ok((Held::One, Presence::Always)),
            [Wrapper::Optional] => Ok((Held::One, Presence::Optional)),
            [Wrapper::Many] => Ok((Held::Many, Presence::Always)),
            [Wrapper::Optional, Wrapper::Many] => {
                Err(optional_list_text(&self.words.many_of(core)))
            }
            _ => Err(one_wrapper_text(
                &self.words.many_of(core),
                &self.words.optional_of(core),
            )),
        }
    }

    fn reference_reading(
        &self,
        type_text: &TypeText,
        target: &str,
        held: Held,
        presence: Presence,
    ) -> TypeReading {
        if held == Held::Many {
            let why = list_of_references_text(&self.words.many_of("Entry"), target);
            return unknown(held, presence, why);
        }
        let found = self.target_found(type_text, target);
        let problem = match &found {
            TargetFound::InSeveral(features) => {
                Some(ambiguous_reference_text(target, features, &type_text.core))
            }
            _ => None,
        };
        let stored = match &found {
            TargetFound::In(feature) if self.is_stored(feature, target) => Stored::Yes,
            _ => Stored::NotYet,
        };
        TypeReading {
            role: Role::Reference,
            kind: String::new(),
            target: Some(Target {
                name: target.to_string(),
                found,
                stored,
            }),
            held,
            presence,
            problem,
        }
    }

    /// Where the root a reference names is. A type in this file (the root, or a child with its
    /// own id) is in this feature. A name that is a root in several features is settled when
    /// exactly one of them is a segment of the type's path: as written, or, for a bare name, as
    /// the file imports it.
    ///
    /// Example: with `Exercise` a root in `catalog` and `exercises`, the field
    /// `exercise: ExerciseId` under `use crate::features::exercises::domain::exercise::ExerciseId;`
    /// refers to `exercises`.
    fn target_found(&self, type_text: &TypeText, target: &str) -> TargetFound {
        if self.type_named(target).is_some() {
            return TargetFound::In(self.feature.to_string());
        }
        let features = self.rules.roots.features_of(target);
        let path = self.path_of(type_text);
        let segments = self.segments(&path);
        let named: Vec<&String> = features
            .iter()
            .filter(|feature| segments.contains(&feature.as_str()))
            .collect();
        match (features, named.as_slice()) {
            ([], _) => TargetFound::NotWritten,
            ([one], _) => TargetFound::In(one.clone()),
            (_, [settled]) => TargetFound::In((*settled).clone()),
            (several, _) => TargetFound::InSeveral(several.to_vec()),
        }
    }

    /// A type's path: as written when it names a path, else the file's import that ends in
    /// it, else the bare name.
    fn path_of(&self, type_text: &TypeText) -> String {
        let squeezed = type_text.squeezed();
        if self.segments(&squeezed).len() > 1 {
            return squeezed;
        }
        let core = type_text.core.as_str();
        self.shape
            .imports
            .iter()
            .find(|import| self.segments(import).last() == Some(&core))
            .cloned()
            .unwrap_or(squeezed)
    }

    /// A path's segments, by the language's separator.
    fn segments<'p>(&self, path: &'p str) -> Vec<&'p str> {
        let separator = &self.words.path_separator;
        match separator.is_empty() {
            true => vec![path],
            false => path.split(separator.as_str()).collect(),
        }
    }

    /// Whether the root's repository exists where `stored` says.
    fn is_stored(&self, feature: &str, name: &str) -> bool {
        let Some(stored) = &self.rules.conventions.stored else {
            return false;
        };
        match fill(stored, &[("feature", feature), ("name", name)]) {
            Ok(path) => (self.rules.is_file)(Path::new(&path)),
            Err(_) => false,
        }
    }

    fn is_owner(&self, core: &str) -> bool {
        self.rules
            .conventions
            .owner
            .as_ref()
            .is_some_and(|owner| TypeText::read(owner, self.words).core == core)
    }

    /// The root's owner field and the type it refers to, when it has one.
    fn owner_of(&self, root: &ModelType) -> Option<Owner> {
        let field = root.fields.iter().find(|field| field.role == Role::Owner)?;
        let core = &field.type_text.core;
        Some(Owner {
            field: field.name.clone(),
            refers_to: self
                .rules
                .conventions
                .reference
                .matched(core)
                .unwrap_or_else(|| core.clone()),
        })
    }

    /// The root's public changing methods, and a problem for each parameter not understood.
    fn changing_methods(&self, root: &TypeShape) -> (Vec<ModelMethod>, Vec<ModelProblem>) {
        let methods: Vec<ModelMethod> = root
            .methods
            .iter()
            .filter(|method| is_changing(method))
            .map(|method| self.model_method(root, method))
            .collect();
        let problems = methods
            .iter()
            .flat_map(|method| {
                method
                    .params
                    .iter()
                    .filter(|param| param.role == Role::Unknown)
                    .map(|param| {
                        let why = unknown_parameter_text(&param.name, &param.type_text.written);
                        self.problem(&root.name, &method.name, why)
                    })
            })
            .collect();
        (methods, problems)
    }

    fn model_method(&self, root: &TypeShape, method: &MethodShape) -> ModelMethod {
        let params = method
            .params
            .iter()
            .map(|param| {
                let reading = self.type_reading(root, &param.type_text);
                ModelParam {
                    name: param.name.clone(),
                    role: reading.role,
                    kind: reading.kind,
                    type_text: param.type_text.clone(),
                }
            })
            .collect();
        ModelMethod {
            name: method.name.clone(),
            receiver: method.receiver,
            params,
            returns: method
                .returns
                .as_ref()
                .map(|returns| returns.written.clone())
                .unwrap_or_default(),
            error: method
                .result
                .as_ref()
                .map(|(_, error)| error.core.clone())
                .unwrap_or_default(),
        }
    }

    /// Whether the core is the id type of a type in this file (`EntryId` beside `Entry`).
    fn is_id_of_a_type_here(&self, core: &str) -> bool {
        self.rules
            .conventions
            .id
            .matched(core)
            .is_some_and(|name| self.type_named(&name).is_some())
    }

    fn type_named(&self, name: &str) -> Option<&'r TypeShape> {
        self.shape.types.iter().find(|found| found.name == name)
    }

    fn problem(&self, type_name: &str, field: &str, why: String) -> ModelProblem {
        ModelProblem {
            type_name: type_name.to_string(),
            field: field.to_string(),
            why,
        }
    }
}

fn unknown(held: Held, presence: Presence, why: String) -> TypeReading {
    TypeReading {
        role: Role::Unknown,
        kind: String::new(),
        target: None,
        held,
        presence,
        problem: Some(why),
    }
}

/// A public method whose receiver changes the value, or consumes it and gives itself back.
fn is_changing(method: &MethodShape) -> bool {
    let gives_itself_back = method.returns.as_ref().is_some_and(TypeText::is_itself)
        || method
            .result
            .as_ref()
            .is_some_and(|(value, _)| value.is_itself());
    method.public == Visibility::Public
        && match method.receiver {
            Receiver::Changes => true,
            Receiver::Consumes => gives_itself_back,
            Receiver::Reads | Receiver::None => false,
        }
}

/// The kinds table read backwards: each type a kind names (the core of its `type` cell, and
/// each word of its `also` cell) to the kind's key. When two kinds name a type, the first by key
/// wins.
///
/// Example: `int = { rust = "i64", accepts = "i32 u32" }` maps `i64`, `i32` and `u32` to `int`;
/// `date = { rust = "time::Date" }` maps `Date` to `date`.
struct KindIndex(BTreeMap<String, String>);

impl KindIndex {
    fn of(rows: &Rows, conventions: &ModelConventions, words: &ShapeWords) -> KindIndex {
        let columns = &conventions.kinds;
        let mut index = BTreeMap::new();
        for (key, cells) in rows {
            let written = cells
                .get(&columns.type_column)
                .filter(|cell| !cell.trim().is_empty())
                .map(|cell| TypeText::read(cell, words).core);
            let also: Vec<String> = columns
                .also_column
                .as_ref()
                .and_then(|column| cells.get(column))
                .map(|cell| cell.split_whitespace().map(str::to_string).collect())
                .unwrap_or_default();
            for core in written.into_iter().chain(also) {
                index.entry(core).or_insert_with(|| key.clone());
            }
        }
        KindIndex(index)
    }

    fn kind_of(&self, core: &str) -> Option<&str> {
        self.0.get(core).map(String::as_str)
    }
}

fn generic_arguments_text(written: &str) -> String {
    format!("{written} has generic arguments that cannot be read")
}

fn optional_list_text(many: &str) -> String {
    format!("write {many}: an empty list already says there are none")
}

fn one_wrapper_text(many: &str, optional: &str) -> String {
    format!("only one wrapper is read: write {many} or {optional}")
}

fn list_of_references_text(many_entries: &str, target: &str) -> String {
    let field = apply_filter("snake", target).unwrap_or_else(|_| target.to_string());
    format!("a list of references needs an owned type: {many_entries} with entry.{field}")
}

fn ambiguous_reference_text(target: &str, features: &[String], core: &str) -> String {
    format!(
        "{target} is a root in {}: import {core} from the one you mean, or write its path",
        joined(features, "and")
    )
}

fn inside_a_module_text(core: &str) -> String {
    format!("{core} is defined inside a module: move it to the top of the file")
}

fn not_understood_text(core: &str, reference_example: &str) -> String {
    format!("{core} is not a kind, a type in this file or a reference ({reference_example})")
}

fn unknown_parameter_text(name: &str, written: &str) -> String {
    format!("the parameter {name}: {written} is not understood")
}

fn holds_back_text(core: &str) -> String {
    format!("{core} holds the type that holds it: an owned type cannot hold its owner")
}

fn owned_generic_text(name: &str) -> String {
    format!("{name} is generic: an owned type cannot have generic parameters")
}

fn cannot_rebuild_text(name: &str, rebuild: &str) -> String {
    format!("{name} has no {rebuild}: generated code cannot rebuild it")
}

/// Items joined with commas and the word before the last: `a`, `a and b`, `a, b and c`.
pub fn joined(items: &[String], word: &str) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} {word} {last}", rest.join(", ")),
    }
}

fn type_datum(found: &ModelType) -> Datum {
    let fields_with = |role: Role| {
        Datum::List(
            found
                .fields
                .iter()
                .filter(|field| field.role == role)
                .map(field_datum)
                .collect(),
        )
    };
    let (parent, parent_field) = found.parent.clone().unwrap_or_default();
    let (form, variants) = match &found.form {
        ModelForm::Struct => ("struct", Vec::new()),
        ModelForm::Enum(variants) => ("enum", variants.iter().map(variant_datum).collect()),
    };
    record([
        ("name", text(&found.name)),
        ("parent", text(&parent)),
        ("parent_field", text(&parent_field)),
        ("many", Datum::Flag(found.held == Held::Many)),
        (
            "optional",
            Datum::Flag(found.presence == Presence::Optional),
        ),
        ("depth", text(&found.depth.to_string())),
        ("form", text(form)),
        ("variants", Datum::List(variants)),
        (
            "fields",
            Datum::List(found.fields.iter().map(field_datum).collect()),
        ),
        ("values", fields_with(Role::Value)),
        ("owns", fields_with(Role::Owned)),
        ("references", fields_with(Role::Reference)),
    ])
}

fn variant_datum((name, data): &(String, VariantData)) -> Datum {
    record([
        ("name", text(name)),
        ("with_data", Datum::Flag(*data == VariantData::Fields)),
    ])
}

fn field_datum(field: &ModelField) -> Datum {
    let target = field.target.as_ref();
    let target_feature = match target.map(|target| &target.found) {
        Some(TargetFound::In(feature)) => feature.as_str(),
        _ => "",
    };
    let written = target.is_some_and(|target| target.found != TargetFound::NotWritten);
    let stored = target.is_some_and(|target| target.stored == Stored::Yes);
    record([
        ("name", text(&field.name)),
        ("role", text(role_word(field.role))),
        ("kind", text(&field.kind)),
        ("type", text(&field.type_text.written)),
        ("core", text(&field.type_text.core)),
        (
            "target",
            text(target.map_or("", |target| target.name.as_str())),
        ),
        ("target_feature", text(target_feature)),
        ("many", Datum::Flag(field.held == Held::Many)),
        (
            "optional",
            Datum::Flag(field.presence == Presence::Optional),
        ),
        ("written", Datum::Flag(written)),
        ("stored", Datum::Flag(stored)),
    ])
}

fn method_datum(method: &ModelMethod) -> Datum {
    let receiver = match method.receiver {
        Receiver::Consumes => "consumes",
        _ => "changes",
    };
    let params = method
        .params
        .iter()
        .map(|param| {
            record([
                ("name", text(&param.name)),
                ("role", text(role_word(param.role))),
                ("kind", text(&param.kind)),
                ("type", text(&param.type_text.written)),
                ("core", text(&param.type_text.core)),
            ])
        })
        .collect();
    record([
        ("name", text(&method.name)),
        ("receiver", text(receiver)),
        ("params", Datum::List(params)),
        ("returns", text(&method.returns)),
        ("error", text(&method.error)),
    ])
}

fn problem_datum(problem: &ModelProblem) -> Datum {
    record([
        ("type", text(&problem.type_name)),
        ("field", text(&problem.field)),
        ("why", text(&problem.why)),
    ])
}

/// The word a role is written with in the datum and on the screen.
pub fn role_word(role: Role) -> &'static str {
    match role {
        Role::Id => "id",
        Role::Owner => "owner",
        Role::Value => "value",
        Role::Reference => "reference",
        Role::Owned => "owned",
        Role::Unknown => "unknown",
    }
}

fn text(value: &str) -> Datum {
    Datum::Text(value.to_string())
}

fn record<const N: usize>(entries: [(&str, Datum); N]) -> Datum {
    Datum::Record(
        entries
            .into_iter()
            .map(|(name, datum)| (name.to_string(), datum))
            .collect(),
    )
}

fn with_entry(datum: Datum, name: &str, value: Datum) -> Datum {
    match datum {
        Datum::Record(mut entries) => {
            entries.insert(name.to_string(), value);
            Datum::Record(entries)
        }
        other => other,
    }
}

fn datum_json(datum: &Datum) -> serde_json::Value {
    match datum {
        Datum::Text(text) => serde_json::Value::String(text.clone()),
        Datum::Flag(flag) => serde_json::Value::Bool(*flag),
        Datum::List(items) => serde_json::Value::Array(items.iter().map(datum_json).collect()),
        Datum::Record(entries) => serde_json::Value::Object(
            entries
                .iter()
                .map(|(name, datum)| (name.clone(), datum_json(datum)))
                .collect(),
        ),
    }
}
