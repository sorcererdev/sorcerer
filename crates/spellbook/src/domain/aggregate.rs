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
//!   and gives itself back (bare or as a result's value). The one `model.toml`'s `edit` names is
//!   the edit, which changes the root's own values.
//! - **Constructor:** the root's public function with no receiver that `model.toml`'s
//!   `constructor` names, giving a new root (bare or as a result's value). A root without one
//!   is still an aggregate: nothing that needs a constructor is generated for it.
//! - **Errors:** a method's error type, when it is an enum in the root's file, with its
//!   variants.
//! - **Shared or one person's:** each reference knows whether the root it names has an owner.
//!
//! A field is tested in this order: its type's own id, the owner, a kind, an owned type, a
//! reference. So `UserId` is the owner, not a reference. A field that passes none is not
//! understood: it is listed as a problem, and the file is still an aggregate.
//!
//! With `fields = "public"` in `model.toml`, every field of a struct the walk reaches (the root
//! and its owned types) must be public; each one that is not is a problem of its own, so all of
//! them are named in one reading.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use sorcerer_core::domain::name_forms::apply_filter;
use sorcerer_core::domain::templates::fill;

use crate::domain::aggregate_paths::MethodReach;
use crate::domain::file_shape::{
    FieldShape, FileShape, GenericArgs, Generics, MethodShape, ParamShape, Receiver, ShapeWords,
    TypeForm, TypeShape, TypeText, Variant, VariantData, Visibility, Wrapper,
};
use crate::domain::model_conventions::{FieldsRule, KindOrder, ModelConventions};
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
    /// The root's owner field; `None` when the root has none.
    pub owner: Option<Owner>,
    /// Whether the root is shared: the one answer the datum, the index and the record give
    /// (see [`root_sharing`]).
    pub sharing: SharedTarget,
    /// The root first, then each owned type in the order the fields reach it.
    pub types: Vec<ModelType>,
    /// The root's public changing methods, in file order.
    pub methods: Vec<ModelMethod>,
    /// The function that makes a new root, or why there is none.
    pub constructor: ConstructorRead,
    /// The name of the changing method that edits the root's values (`model.toml`'s `edit`);
    /// `None` when the root has no changing method of that name.
    pub edit: Option<String>,
    pub problems: Vec<ModelProblem>,
    /// The order the kinds table gives its kinds in, for the kinds this aggregate uses (see
    /// [`KindOrder`]).
    pub kind_order: KindOrder,
}

/// The field that makes a root one person's, and what its type refers to.
///
/// Example: `owner: UserId` with `reference = "{= target =}Id"` is the field `owner` referring
/// to `User`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    pub field: String,
    pub refers_to: String,
    /// `Optional` for `owner: Option<UserId>`: still one person's, but a row without an owner
    /// is no one's to see.
    pub presence: Presence,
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
    Enum(Vec<ModelVariant>),
}

/// One variant of an enum, with its fields read as a struct's are (a field by position is
/// named `0`, `1`, …).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelVariant {
    pub name: String,
    pub data: VariantData,
    pub fields: Vec<ModelField>,
}

impl ModelType {
    /// The type's own fields, then each variant's, in written order.
    pub fn fields_and_variant_fields(&self) -> impl Iterator<Item = &ModelField> {
        self.fields.iter().chain(self.variant_fields())
    }

    /// Each variant's fields, in written order; none for a struct.
    ///
    /// Example: `enum Load { Bodyweight, Added { weight: Weight } }` gives the one field
    /// `weight`.
    pub fn variant_fields(&self) -> impl Iterator<Item = &ModelField> {
        let variants = match &self.form {
            ModelForm::Enum(variants) => variants.as_slice(),
            ModelForm::Struct => &[],
        };
        variants.iter().flat_map(|variant| &variant.fields)
    }
}

impl ModelForm {
    /// Whether this is an enum one of whose variants holds data.
    pub fn is_enum_with_data(&self) -> bool {
        match self {
            ModelForm::Enum(variants) => variants
                .iter()
                .any(|variant| variant.data == VariantData::Fields),
            ModelForm::Struct => false,
        }
    }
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
    /// A place in a list, counted from 0 (the language's `position` type, `usize` in Rust).
    /// Only a method's parameter is one: a field of that type is read as any other.
    Position,
    /// None of these: listed among the problems.
    Unknown,
}

/// The root a reference names, and where it was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub name: String,
    pub found: TargetFound,
    pub stored: Stored,
    pub shared: SharedTarget,
    pub is: TargetIs,
}

/// Whether a reference names another root, or a part of this same aggregate (a child with its
/// own id, such as `entry: EntryId` in `Workout`). Generated code checks ownership only of what
/// is not a part, so a reference not known to be a part is checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetIs {
    PartOfThisAggregate,
    Root,
}

/// Whether the root a reference names is shared (its type has no owner field) or one
/// person's. Generated code checks that a reference to one person's root is one of theirs.
///
/// Example: `exercise: ExerciseId` with `Exercise` holding no `UserId` is `Yes`;
/// `workout: WorkoutId` with `Workout { owner: UserId, … }` is `No`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharedTarget {
    Yes,
    No,
    /// The root is not read: not written yet, a root in several features, or in a file that
    /// is not an aggregate.
    Unknown,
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
    /// The error's variants when it is an enum in the root's file; none otherwise.
    pub error_variants: Vec<ErrorVariant>,
    /// The part it acts on and how its parameters find it (see [`MethodReach`]).
    pub reach: MethodReach,
}

/// The root's constructor as read: found, missing, or not looked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConstructorRead {
    /// `model.toml` names no constructor, so none is read.
    NotLookedFor,
    /// The root's type has no public function of this name that gives a new root. Not a
    /// problem: what needs a constructor (create) is left out.
    Missing {
        name: String,
    },
    Found(ModelConstructor),
}

impl ConstructorRead {
    /// The constructor, when one was found.
    pub fn found(&self) -> Option<&ModelConstructor> {
        match self {
            ConstructorRead::Found(constructor) => Some(constructor),
            ConstructorRead::NotLookedFor | ConstructorRead::Missing { .. } => None,
        }
    }
}

/// The function that makes a new root, read as a method is.
///
/// Example: `pub fn new(owner: UserId, performed_on: time::Date) -> Result<Self, WorkoutError>`
/// is `new` with the parameters `owner` and `performed_on`, the error `WorkoutError` and that
/// enum's variants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelConstructor {
    pub name: String,
    pub params: Vec<ModelParam>,
    /// The return type as written (`Self`, `Result<Self, WorkoutError>`).
    pub returns: String,
    /// The error type when it returns the language's result; empty otherwise.
    pub error: String,
    pub error_variants: Vec<ErrorVariant>,
}

/// One variant of an error enum defined in the root's file.
///
/// Example: `enum WorkoutError { NoSuchEntry, BadReps(u32) }` has `NoSuchEntry` with no data
/// and `BadReps` with data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorVariant {
    pub name: String,
    pub data: VariantData,
}

/// One parameter of a changing method or of the constructor, read as a field is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelParam {
    pub name: String,
    pub role: Role,
    pub kind: String,
    pub type_text: TypeText,
    /// The root a reference names; `None` for any other role.
    pub target: Option<Target>,
    pub held: Held,
    pub presence: Presence,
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

/// Every root by name, with the features it is a root in (sorted), and whether each is shared:
/// what references resolve against.
///
/// Example: `Exercise` a root in `catalog` and `exercises` is `{ Exercise: [catalog, exercises] }`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RootIndex {
    features: BTreeMap<String, Vec<String>>,
    /// By feature and name.
    sharing: BTreeMap<(String, String), SharedTarget>,
}

/// One root as the index takes it: its name, its feature and whether it is shared.
pub struct IndexedRoot {
    pub name: String,
    pub feature: String,
    pub shared: SharedTarget,
}

impl RootIndex {
    /// The index of these roots.
    pub fn of(roots: impl IntoIterator<Item = IndexedRoot>) -> RootIndex {
        let mut features: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut sharing = BTreeMap::new();
        for root in roots {
            features
                .entry(root.name.clone())
                .or_default()
                .push(root.feature.clone());
            sharing.insert((root.feature, root.name), root.shared);
        }
        features.values_mut().for_each(|features| {
            features.sort();
            features.dedup();
        });
        RootIndex { features, sharing }
    }

    /// The features a root of this name is in; none when there is no such root.
    pub fn features_of(&self, name: &str) -> &[String] {
        self.features
            .get(name)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// Whether the root of this name in this feature is shared; `Unknown` when the index has
    /// no such root.
    pub fn sharing_of(&self, feature: &str, name: &str) -> SharedTarget {
        self.sharing
            .get(&(feature.to_string(), name.to_string()))
            .copied()
            .unwrap_or(SharedTarget::Unknown)
    }
}

/// Whether a root's type is shared: `No` when any of its fields (an enum's variants' too), in
/// any wrapper, is of `model.toml`'s `owner` type; `Yes` otherwise (every root is shared when
/// there is no `owner`). It fails toward one person's: `owner: Option<UserId>` is `No`.
///
/// Example: `Workout { owner: UserId, … }` with `owner = "UserId"` is `No`.
pub fn root_sharing(
    root: &TypeShape,
    words: &ShapeWords,
    conventions: &ModelConventions,
) -> SharedTarget {
    let Some(owner) = &conventions.owner else {
        return SharedTarget::Yes;
    };
    let owner_core = TypeText::read(owner, words).core;
    let fields: Vec<&FieldShape> = match &root.form {
        TypeForm::Struct(fields) => fields.iter().collect(),
        TypeForm::Enum(variants) => variants.iter().flat_map(|v| &v.fields).collect(),
    };
    let has_owner = fields
        .iter()
        .any(|field| field.type_text.core == owner_core);
    match has_owner {
        true => SharedTarget::No,
        false => SharedTarget::Yes,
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

/// Whether a field of a type other than the named one holds the named type, in any wrapper, an
/// enum's variants' fields included.
///
/// Example: `enum Load { Bodyweight, Added { plates: Vec<Plate> } }` reaches `Plate`, so a
/// `Plate` with its own id is a part, not a second root.
fn is_reached_from_another(shape: &FileShape, name: &str) -> bool {
    shape
        .types
        .iter()
        .filter(|holder| holder.name != name)
        .any(|holder| match &holder.form {
            TypeForm::Struct(fields) => fields.iter().any(|field| field.type_text.core == name),
            TypeForm::Enum(variants) => variants
                .iter()
                .flat_map(|variant| &variant.fields)
                .any(|field| field.type_text.core == name),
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
        let sharing = root_sharing(root, &shape.words, rules.conventions);
        let reader = Reader::new(shape, feature, rules, sharing, &root.name);
        let walk = reader.walk_owned(root);
        let (methods, method_problems) = reader.changing_methods(root, &walk.types);
        let (constructor, constructor_problems) = reader.constructor(root);
        let private_fields = reader.private_fields(&walk.types);
        Ok(Aggregate {
            name: root.name.clone(),
            feature: feature.to_string(),
            file: file.to_path_buf(),
            id: rules.conventions.id.written(&root.name),
            owner: reader.owner_of(&walk.types[0]),
            sharing,
            types: walk.types,
            edit: edit_of(&methods, rules.conventions),
            methods,
            constructor,
            problems: [
                walk.problems,
                method_problems,
                constructor_problems,
                private_fields,
            ]
            .concat(),
            kind_order: KindOrder::of(&rules.conventions.kinds, rules.kinds),
        })
    }

    /// The root's own type: the first of `types`.
    pub fn root(&self) -> &ModelType {
        &self.types[0]
    }

    /// Every reference at any depth, each with the type it is in and, for a field of an enum's
    /// variant, that variant: a type's own fields first, then its variants' in order.
    ///
    /// Example: with `enum Load { Bodyweight, Assisted { by: ExerciseId } }` owned by `Set`,
    /// `Load`'s `by` is listed with the variant `Assisted`.
    pub fn all_references(&self) -> Vec<HeldReference<'_>> {
        self.types
            .iter()
            .flat_map(|holder| {
                let own = holder.fields.iter().map(move |field| HeldReference {
                    holder,
                    variant: None,
                    field,
                });
                let in_variants = match &holder.form {
                    ModelForm::Enum(variants) => variants.as_slice(),
                    ModelForm::Struct => &[],
                };
                let of_variants = in_variants.iter().flat_map(move |variant| {
                    variant.fields.iter().map(move |field| HeldReference {
                        holder,
                        variant: Some(variant.name.as_str()),
                        field,
                    })
                });
                own.chain(of_variants)
            })
            .filter(|held| held.field.role == Role::Reference)
            .collect()
    }
}

/// A reference somewhere in an aggregate: the type that holds it, the variant it is in when the
/// type is an enum, and the field.
pub struct HeldReference<'a> {
    pub holder: &'a ModelType,
    pub variant: Option<&'a str>,
    pub field: &'a ModelField,
}

impl HeldReference<'_> {
    /// Where the reference is, by type: `Entry.exercise`, or `Load.Assisted.by` in a variant.
    pub fn address(&self) -> String {
        match self.variant {
            Some(variant) => format!("{}.{variant}.{}", self.holder.name, self.field.name),
            None => format!("{}.{}", self.holder.name, self.field.name),
        }
    }
}

/// Whether a reference names a type this file defines, or resolves elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Here {
    Defined,
    Elsewhere,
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
    /// Whether this file's root is shared: what a reference to a type of this file is.
    own_sharing: SharedTarget,
    /// This file's root: a reference to it names a root, to another type of the file a part.
    root_name: &'r str,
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
    fn new(
        shape: &'r FileShape,
        feature: &'r str,
        rules: &'r ModelRules<'r>,
        own_sharing: SharedTarget,
        root_name: &'r str,
    ) -> Reader<'r> {
        Reader {
            shape,
            feature,
            rules,
            words: &shape.words,
            kinds: KindIndex::of(rules.kinds, rules.conventions, &shape.words),
            own_sharing,
            root_name,
        }
    }

    /// The root and every owned type, walking depth first from the root's fields, then
    /// reaching the types only an enum's variants hold, with the problems of their fields and
    /// of their rebuilding.
    ///
    /// The variants come second so that a type a plain field holds takes its parent, wrapping
    /// and depth from that field, wherever it sits in the walk.
    ///
    /// Example: with `struct Plan { load: Load, spare: Option<Weight> }` and
    /// `enum Load { Bodyweight, Added { weight: Weight } }`, `Weight` is held by `Plan.spare`
    /// (optional, depth 1), not by `Load.weight`.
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
        let by_fields = self.visit(start, &[], empty);
        self.reach_through_variants(by_fields, 0)
    }

    /// Adds a reached type, then visits each owned type its own fields reach that is not yet in
    /// the walk (an enum's variants wait for `reach_through_variants`). `above` is the types
    /// between the root and this one.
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

    /// Visits, for each walked type from the one at `next` on, the owned types its variants'
    /// fields reach that the walk does not have yet. A type reached this way is walked as any
    /// other, and its own variants are read in turn when the walk gets to it.
    ///
    /// Example: `enum Load { Bodyweight, Added { weight: Weight } }`, with no plain field
    /// holding `Weight`, adds `Weight` held by `Load` in its field `weight`.
    fn reach_through_variants(&self, walk: Walk, next: usize) -> Walk {
        let Some(holder) = walk.types.get(next).cloned() else {
            return walk;
        };
        let walk = self.follow_variant_fields(&holder, walk);
        self.reach_through_variants(walk, next + 1)
    }

    /// Visits each owned type a walked type's variants' fields reach, as `follow` does for a
    /// plain field.
    fn follow_variant_fields(&self, holder: &ModelType, walk: Walk) -> Walk {
        let Some(shape) = self.type_named(&holder.name) else {
            return walk;
        };
        let reached = Reached {
            shape,
            parent: holder.parent.clone(),
            held: holder.held,
            presence: holder.presence,
            depth: holder.depth,
        };
        let path = path_to(&walk.types, holder);
        let path: Vec<&str> = path.iter().map(String::as_str).collect();
        holder
            .variant_fields()
            .filter(|field| field.role == Role::Owned)
            .fold(walk, |walk, field| {
                self.follow(&reached, field, &path, walk)
            })
    }

    /// Visits the type an owned field reaches, unless the walk already has it, or it is one of
    /// the types on the path to its holder (a problem: it would hold itself).
    fn follow(&self, holder: &Reached<'_>, field: &ModelField, path: &[&str], walk: Walk) -> Walk {
        let core = field.type_text.core.as_str();
        if path.contains(&core) {
            let problem = problem(&holder.shape.name, &field.name, holds_back_text(core));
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
            TypeForm::Enum(variants) => {
                let read: Vec<(ModelVariant, Vec<ModelProblem>)> = variants
                    .iter()
                    .map(|variant| self.variant(shape, variant))
                    .collect();
                let problems = read.iter().flat_map(|(_, found)| found.clone()).collect();
                let variants = read.into_iter().map(|(variant, _)| variant).collect();
                (ModelForm::Enum(variants), Vec::new(), problems)
            }
            TypeForm::Struct(fields) => {
                let (fields, problems) = self.fields(shape, fields, "");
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
            .then(|| problem(&shape.name, "", owned_generic_text(&shape.name)));
        let cannot_rebuild = match (&self.rules.conventions.rebuild, &shape.form) {
            (Some(rebuild), TypeForm::Struct(_))
                if !shape.methods.iter().any(|method| &method.name == rebuild) =>
            {
                Some(problem(
                    &shape.name,
                    "",
                    cannot_rebuild_text(&shape.name, rebuild),
                ))
            }
            _ => None,
        };
        generic.into_iter().chain(cannot_rebuild).collect()
    }

    /// A problem for each field of the walked structs (the root and its owned types) that is
    /// not public, when `fields = "public"`, in walk order. An enum's fields are left alone:
    /// they are as visible as the enum. These come after every other problem, because a layout
    /// that stops on a field not understood quotes the first problem naming that field.
    ///
    /// Example: `pub struct Entry { pub exercise: ExerciseId, note: String }` gives one problem,
    /// "Entry.note is private: this project's generated code reads fields directly (write it
    /// pub)".
    fn private_fields(&self, walked: &[ModelType]) -> Vec<ModelProblem> {
        if self.rules.conventions.fields != Some(FieldsRule::Public) {
            return Vec::new();
        }
        walked
            .iter()
            .filter_map(|model_type| self.type_named(&model_type.name))
            .flat_map(|shape| match &shape.form {
                TypeForm::Struct(fields) => fields
                    .iter()
                    .filter(|field| field.public == Visibility::Private)
                    .map(|field| self.private_field(shape, field))
                    .collect(),
                TypeForm::Enum(_) => Vec::new(),
            })
            .collect()
    }

    fn private_field(&self, shape: &TypeShape, field: &FieldShape) -> ModelProblem {
        let why = private_field_text(&shape.name, &field.name, self.words.public.first());
        problem(&shape.name, &field.name, why)
    }

    /// A struct's or a variant's fields, read, and a problem for each not understood, its
    /// field named after `prefix` (`Kg.` for a variant's).
    fn fields(
        &self,
        holder: &TypeShape,
        fields: &[FieldShape],
        prefix: &str,
    ) -> (Vec<ModelField>, Vec<ModelProblem>) {
        let read: Vec<(ModelField, Option<String>)> = fields
            .iter()
            .map(|field| self.field(holder, &field.name, &field.type_text))
            .collect();
        let problems = read
            .iter()
            .filter_map(|(field, why)| {
                let named = format!("{prefix}{}", field.name);
                Some(problem(&holder.name, &named, why.clone()?))
            })
            .collect();
        let fields = read.into_iter().map(|(field, _)| field).collect();
        (fields, problems)
    }

    fn variant(&self, holder: &TypeShape, variant: &Variant) -> (ModelVariant, Vec<ModelProblem>) {
        let prefix = format!("{}.", variant.name);
        let (fields, problems) = self.fields(holder, &variant.fields, &prefix);
        let read = ModelVariant {
            name: variant.name.clone(),
            data: variant.data,
            fields,
        };
        (read, problems)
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
        // An optional owner is still the owner: reading it as a reference would make the
        // root look shared and turn the ownership checks off.
        if held == Held::One && self.is_owner(core) {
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
            false => not_understood_text(
                core,
                self.kinds.types_shown(),
                &conventions.reference.written("…"),
            ),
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
        let here = self.defined_here(type_text, target);
        let shared = self.sharing_of_target(&found, target, here);
        let is = match here {
            Here::Defined if target != self.root_name => TargetIs::PartOfThisAggregate,
            _ => TargetIs::Root,
        };
        TypeReading {
            role: Role::Reference,
            kind: String::new(),
            target: Some(Target {
                name: target.to_string(),
                found,
                stored,
                shared,
                is,
            }),
            held,
            presence,
            problem,
        }
    }

    /// Whether a reference names a type this file defines: the type is here, and the reference
    /// names it bare, neither path-qualified nor imported. An import or a path wins over a
    /// local type of the same name, so the reference resolves through the roots (and is
    /// checked as another root's).
    ///
    /// Example: `exercise: ExerciseId` with `use crate::features::exercises::…::ExerciseId;`
    /// names the root in `exercises` even when this file also defines a struct `Exercise`.
    fn defined_here(&self, type_text: &TypeText, target: &str) -> Here {
        let bare = self.segments(&self.path_of(type_text)).len() == 1;
        match (self.type_named(target), bare) {
            (Some(_), true) => Here::Defined,
            _ => Here::Elsewhere,
        }
    }

    /// Where the root a reference names is. A type this file defines (see
    /// [`Reader::defined_here`]: the root, or a child with its own id) is in this feature. A
    /// name that is a root in several features is settled when exactly one of them is a
    /// segment of the type's path: as written, or, for a bare name, as the file imports it.
    ///
    /// Example: with `Exercise` a root in `catalog` and `exercises`, the field
    /// `exercise: ExerciseId` under `use crate::features::exercises::domain::exercise::ExerciseId;`
    /// refers to `exercises`.
    fn target_found(&self, type_text: &TypeText, target: &str) -> TargetFound {
        if self.defined_here(type_text, target) == Here::Defined {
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

    /// Whether the root a reference names is shared: a type of this file is as shared as its
    /// root; another file's root as the index read it.
    fn sharing_of_target(&self, found: &TargetFound, target: &str, here: Here) -> SharedTarget {
        match found {
            TargetFound::In(_) if here == Here::Defined => self.own_sharing,
            TargetFound::In(feature) => self.rules.roots.sharing_of(feature, target),
            TargetFound::InSeveral(_) | TargetFound::NotWritten => SharedTarget::Unknown,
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
            presence: field.presence,
            field: field.name.clone(),
            refers_to: self
                .rules
                .conventions
                .reference
                .matched(core)
                .unwrap_or_else(|| core.clone()),
        })
    }

    /// The root's public changing methods, each with its reach among the walked types, and a
    /// problem for each parameter not understood.
    fn changing_methods(
        &self,
        root: &TypeShape,
        types: &[ModelType],
    ) -> (Vec<ModelMethod>, Vec<ModelProblem>) {
        let methods: Vec<ModelMethod> = root
            .methods
            .iter()
            .filter(|method| is_changing(method))
            .map(|method| self.model_method(root, method, types))
            .collect();
        let problems = methods
            .iter()
            .flat_map(|method| param_problems(&root.name, &method.name, &method.params))
            .collect();
        (methods, problems)
    }

    fn model_method(
        &self,
        root: &TypeShape,
        method: &MethodShape,
        types: &[ModelType],
    ) -> ModelMethod {
        let error = error_of(method);
        let params = self.params(root, &method.params);
        ModelMethod {
            name: method.name.clone(),
            receiver: method.receiver,
            reach: MethodReach::of(&params, types),
            params,
            returns: returns_of(method),
            error_variants: self.error_variants(&error),
            error,
        }
    }

    /// The constructor `model.toml` names, when the root's type has it (see [`makes_the_root`]),
    /// and a problem for each parameter not understood. No constructor is not a problem.
    fn constructor(&self, root: &TypeShape) -> (ConstructorRead, Vec<ModelProblem>) {
        let Some(name) = &self.rules.conventions.constructor else {
            return (ConstructorRead::NotLookedFor, Vec::new());
        };
        let found = root
            .methods
            .iter()
            .find(|method| &method.name == name && makes_the_root(method, root));
        let Some(found) = found else {
            let missing = ConstructorRead::Missing { name: name.clone() };
            return (missing, Vec::new());
        };
        let params = self.params(root, &found.params);
        let problems = param_problems(&root.name, &found.name, &params);
        let error = error_of(found);
        let constructor = ModelConstructor {
            name: found.name.clone(),
            params,
            returns: returns_of(found),
            error_variants: self.error_variants(&error),
            error,
        };
        (ConstructorRead::Found(constructor), problems)
    }

    /// A function's parameters, each read as a field of the root is, except that a parameter
    /// of the language's position type is a place in a list.
    fn params(&self, root: &TypeShape, params: &[ParamShape]) -> Vec<ModelParam> {
        params
            .iter()
            .map(|param| {
                let reading = match self.is_position(&param.type_text) {
                    true => position_reading(),
                    false => self.type_reading(root, &param.type_text),
                };
                ModelParam {
                    name: param.name.clone(),
                    role: reading.role,
                    kind: reading.kind,
                    type_text: param.type_text.clone(),
                    target: reading.target,
                    held: reading.held,
                    presence: reading.presence,
                }
            })
            .collect()
    }

    /// The variants of the error type when it is an enum in this file; none otherwise (an
    /// error defined in another file, or no error).
    fn error_variants(&self, error: &str) -> Vec<ErrorVariant> {
        match self.type_named(error).map(|found| &found.form) {
            Some(TypeForm::Enum(variants)) => variants
                .iter()
                .map(|variant| ErrorVariant {
                    name: variant.name.clone(),
                    data: variant.data,
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Whether a parameter's type is the language's position type, bare (`usize`, not
    /// `Option<usize>`).
    fn is_position(&self, type_text: &TypeText) -> bool {
        !self.words.position.is_empty()
            && type_text.wrappers.is_empty()
            && type_text.core == self.words.position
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
}

/// The names of the walked types from the root down to this one, this one included, following
/// each type's parent.
///
/// Example: `Weight`, held by `Set`, held by `Entry`, held by `Workout`, gives
/// `["Workout", "Entry", "Set", "Weight"]`.
fn path_to(walked: &[ModelType], model_type: &ModelType) -> Vec<String> {
    let parent = model_type
        .parent
        .as_ref()
        .and_then(|(holder, _)| walked.iter().find(|known| &known.name == holder));
    let above = parent
        .map(|parent| path_to(walked, parent))
        .unwrap_or_default();
    [above, vec![model_type.name.clone()]].concat()
}

/// A problem about a type's field (or method); an empty field is about the whole type.
fn problem(type_name: &str, field: &str, why: String) -> ModelProblem {
    ModelProblem {
        type_name: type_name.to_string(),
        field: field.to_string(),
        why,
    }
}

fn position_reading() -> TypeReading {
    TypeReading {
        role: Role::Position,
        kind: String::new(),
        target: None,
        held: Held::One,
        presence: Presence::Always,
        problem: None,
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

/// A problem for each parameter of a function of the root that is not understood.
fn param_problems(root: &str, function: &str, params: &[ModelParam]) -> Vec<ModelProblem> {
    params
        .iter()
        .filter(|param| param.role == Role::Unknown)
        .map(|param| {
            let why = unknown_parameter_text(&param.name, &param.type_text.written);
            problem(root, function, why)
        })
        .collect()
}

/// The return type as written; empty when none is.
fn returns_of(method: &MethodShape) -> String {
    method
        .returns
        .as_ref()
        .map(|returns| returns.written.clone())
        .unwrap_or_default()
}

/// The error type's core when the function returns the language's result; empty otherwise.
fn error_of(method: &MethodShape) -> String {
    method
        .result
        .as_ref()
        .map(|(_, error)| error.core.clone())
        .unwrap_or_default()
}

/// The edit method's name, when `model.toml` names one and the root has a changing method of
/// that name.
fn edit_of(methods: &[ModelMethod], conventions: &ModelConventions) -> Option<String> {
    conventions
        .edit
        .as_ref()
        .filter(|name| methods.iter().any(|method| &method.name == *name))
        .cloned()
}

/// A public function with no receiver that gives the root back: itself, or the root's type,
/// bare or as the language's result's value.
///
/// Example: `pub fn new(…) -> Self` and `pub fn new(…) -> Result<Workout, WorkoutError>` make a
/// `Workout`; `fn new(…) -> Self` (private) and `pub fn new(&self) -> Self` do not.
fn makes_the_root(method: &MethodShape, root: &TypeShape) -> bool {
    let is_the_root = |found: &TypeText| {
        found.is_itself()
            || (found.core == root.name
                && found.wrappers.is_empty()
                && found.generic_args == GenericArgs::None)
    };
    let gives_it = method.returns.as_ref().is_some_and(is_the_root)
        || method
            .result
            .as_ref()
            .is_some_and(|(value, _)| is_the_root(value));
    method.public == Visibility::Public && method.receiver == Receiver::None && gives_it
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
struct KindIndex {
    kind_of_type: BTreeMap<String, String>,
    types_shown: Vec<String>,
}

impl KindIndex {
    fn of(rows: &Rows, conventions: &ModelConventions, words: &ShapeWords) -> KindIndex {
        let columns = &conventions.kinds;
        let mut index = BTreeMap::new();
        for (key, cells) in rows {
            let cell = cells
                .get(&columns.type_column)
                .filter(|cell| !cell.trim().is_empty());
            let written = cell.map(|cell| TypeText::read(cell, words).core);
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
        KindIndex {
            kind_of_type: index,
            types_shown: types_shown(rows, &columns.type_column),
        }
    }

    fn kind_of(&self, core: &str) -> Option<&str> {
        self.kind_of_type.get(core).map(String::as_str)
    }

    /// The kinds' types as the kinds table writes them, to tell a person what would have worked.
    ///
    /// Example: `bool, time::Date, f64, i64 and String` for the kinds `bool`, `date`, `float`,
    /// `int` and `text`; a kind with no type (`ref`) adds nothing.
    fn types_shown(&self) -> &[String] {
        &self.types_shown
    }
}

/// The type cells of the kinds table in its row order: empty cells left out, a repeated type
/// once, and a path from `crate::` as its last segment only.
fn types_shown(rows: &Rows, type_column: &str) -> Vec<String> {
    let mut shown: Vec<String> = Vec::new();
    for cell in rows.values().filter_map(|cells| cells.get(type_column)) {
        let cell = cell.trim();
        let text = match cell.starts_with("crate::") {
            true => cell.rsplit("::").next().unwrap_or(cell),
            false => cell,
        };
        if !text.is_empty() && !shown.iter().any(|already| already == text) {
            shown.push(text.to_string());
        }
    }
    shown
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

/// Example: `NaiveDate is not a kind, a type in this file or a reference (ExerciseId); the
/// kinds' types are String, i64 and time::Date`. With no kinds' types the sentence stops at the
/// closing bracket.
fn not_understood_text(core: &str, kinds: &[String], reference_example: &str) -> String {
    let first =
        format!("{core} is not a kind, a type in this file or a reference ({reference_example})");
    match kinds.is_empty() {
        true => first,
        false => format!("{first}; the kinds' types are {}", joined(kinds, "and")),
    }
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

/// Why a field must be public, with the language's first `public` word as the fix.
fn private_field_text(type_name: &str, field: &str, public_word: Option<&String>) -> String {
    let fix = match public_word {
        Some(word) => format!(" (write it {word})"),
        None => String::new(),
    };
    format!(
        "{type_name}.{field} is private: this project's generated code reads fields directly{fix}"
    )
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
