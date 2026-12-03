//! An aggregate as a template and `--json` read it: one record of text, flags and lists (see
//! `model_schema` for its parts), built from what [`Aggregate::read`] found.

use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::domain::template_blocks::Datum;

use crate::domain::aggregate::{
    Aggregate, ErrorVariant, Held, HeldReference, ModelConstructor, ModelField, ModelForm,
    ModelMethod, ModelParam, ModelProblem, ModelType, ModelVariant, Presence, Role, SharedTarget,
    Stored, Target, TargetFound, TargetIs,
};
use crate::domain::aggregate_paths::{MethodPath, id_path};
use crate::domain::file_shape::{Receiver, VariantData};

impl Aggregate {
    /// The model as a template reads it: a record of the root's name, feature, file, id, owner,
    /// `shared`, its `types` (root first, each with `parent`, `fields`, `values`, `owns`,
    /// `references` and `id_path`, the parts with an id that hold it), the root's own `fields`,
    /// `values`, `owns` and `references`, `all_references` (each with `in` and `variant`, an enum
    /// variant's fields included), `methods` (each with its `error_variants`, `edit` marking the
    /// edit method, and where it acts: `acts_on`, `counts`, `one_path`; see [`MethodReach`]), `edit`
    /// (the edit method's name, or empty), `constructor` (one record, every part empty when the
    /// root has none), `problems`, and `used_kinds`: each kind a field of any type or variant
    /// has, once, in the kinds table's import order (see [`KindOrder`]), as `{ kind }`.
    ///
    /// Example: `{= for t in root.types =}{= t.name =} {= end =}` over the design example writes
    /// `Workout Entry Set Weight Unit `; its `used_kinds` are `date`, `float`, `int`, `text`
    /// (its id, owner and references have no kind, so they are left out).
    ///
    /// [`KindOrder`]: crate::domain::model_conventions::KindOrder
    /// [`MethodReach`]: crate::domain::aggregate_paths::MethodReach
    pub fn datum(&self) -> Datum {
        let root = type_datum(self.root());
        let root_part = |part: &str| match &root {
            Datum::Record(entries) => entries.get(part).cloned().unwrap_or(Datum::List(vec![])),
            _ => Datum::List(vec![]),
        };
        let all_references = self.all_references().iter().map(reference_datum).collect();
        record([
            ("name", text(&self.name)),
            ("feature", text(&self.feature)),
            ("file", text(&forward_slashes(&self.file))),
            ("id", text(&self.id)),
            (
                "owner",
                text(self.owner.as_ref().map_or("", |owner| owner.field.as_str())),
            ),
            ("shared", Datum::Flag(self.sharing == SharedTarget::Yes)),
            (
                "types",
                Datum::List(
                    self.types
                        .iter()
                        .map(|found| {
                            with_entry(
                                type_datum(found),
                                "id_path",
                                id_path_datum(found, &self.types),
                            )
                        })
                        .collect(),
                ),
            ),
            ("fields", root_part("fields")),
            ("values", root_part("values")),
            ("owns", root_part("owns")),
            ("references", root_part("references")),
            ("all_references", Datum::List(all_references)),
            (
                "methods",
                Datum::List(
                    self.methods
                        .iter()
                        .map(|method| method_datum(&self.name, method, self.edit.as_deref()))
                        .collect(),
                ),
            ),
            ("edit", text(self.edit.as_deref().unwrap_or_default())),
            (
                "constructor",
                constructor_datum(&self.name, self.constructor.found()),
            ),
            (
                "problems",
                Datum::List(self.problems.iter().map(problem_datum).collect()),
            ),
            (
                "used_kinds",
                used_kinds_datum(self.kind_order.used(self.field_kinds())),
            ),
        ])
    }

    /// The kind of every field of every type, an enum's variants' fields included.
    fn field_kinds(&self) -> impl Iterator<Item = &str> {
        self.all_fields().map(|field| field.kind.as_str())
    }

    fn all_fields(&self) -> impl Iterator<Item = &ModelField> {
        self.types.iter().flat_map(|found| {
            let variants = match &found.form {
                ModelForm::Enum(variants) => variants.as_slice(),
                ModelForm::Struct => &[],
            };
            found
                .fields
                .iter()
                .chain(variants.iter().flat_map(|variant| variant.fields.iter()))
        })
    }

    /// The model as JSON, the same shape as [`Aggregate::datum`]: text is a string, a flag a
    /// boolean, a list an array, a record an object.
    pub fn json(&self) -> serde_json::Value {
        datum_json(&self.datum())
    }
}

fn type_datum(found: &ModelType) -> Datum {
    let field_of = |field: &ModelField| field_datum(&found.name, field);
    let fields_with = |role: Role| {
        Datum::List(
            found
                .fields
                .iter()
                .filter(|field| field.role == role)
                .map(field_of)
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
            Datum::List(found.fields.iter().map(field_of).collect()),
        ),
        ("values", fields_with(Role::Value)),
        ("owns", fields_with(Role::Owned)),
        ("references", fields_with(Role::Reference)),
    ])
}

/// The parts with an id of their own that hold a type, outermost first, each `{ name }`.
fn id_path_datum(found: &ModelType, types: &[ModelType]) -> Datum {
    let names = id_path(&found.name, types);
    Datum::List(
        names
            .iter()
            .map(|name| record([("name", text(name))]))
            .collect(),
    )
}

fn variant_datum(variant: &ModelVariant) -> Datum {
    record([
        ("name", text(&variant.name)),
        (
            "with_data",
            Datum::Flag(variant.data == VariantData::Fields),
        ),
    ])
}

/// A reference anywhere in the aggregate: its field, `in` (the type holding it), `variant` (the
/// enum variant it is in, empty for a type's own field) and its address by type.
fn reference_datum(held: &HeldReference) -> Datum {
    let in_type = with_entry(
        field_datum(&held.holder.name, held.field),
        "in",
        text(&held.holder.name),
    );
    let with_variant = with_entry(in_type, "variant", text(held.variant.unwrap_or_default()));
    with_entry(with_variant, "address", text(&held.address()))
}

/// A field of the type named `holder`.
fn field_datum(holder: &str, field: &ModelField) -> Datum {
    let target = field.target.as_ref();
    let written = target.is_some_and(|target| target.found != TargetFound::NotWritten);
    let stored = target.is_some_and(|target| target.stored == Stored::Yes);
    let [target_name, target_feature, target_shared, target_part] = target_parts(target);
    record([
        ("name", text(&field.name)),
        ("address", text(&format!("{holder}.{}", field.name))),
        ("role", text(role_word(field.role))),
        ("kind", text(&field.kind)),
        ("type", text(&field.type_text.written)),
        ("core", text(&field.type_text.core)),
        target_name,
        target_feature,
        target_shared,
        target_part,
        ("many", Datum::Flag(field.held == Held::Many)),
        (
            "optional",
            Datum::Flag(field.presence == Presence::Optional),
        ),
        ("written", Datum::Flag(written)),
        ("stored", Datum::Flag(stored)),
    ])
}

/// A reference's `target` (the root it names), `target_feature` (where that root is, when one
/// feature has it), `target_shared` (yes only when that root is known to be shared) and
/// `target_part` (yes when it names a part of this same aggregate); empty and no for anything
/// that is not a reference.
fn target_parts(target: Option<&Target>) -> [(&'static str, Datum); 4] {
    let feature = match target.map(|target| &target.found) {
        Some(TargetFound::In(feature)) => feature.as_str(),
        _ => "",
    };
    let shared = target.is_some_and(|target| target.shared == SharedTarget::Yes);
    let part = target.is_some_and(|target| target.is == TargetIs::PartOfThisAggregate);
    [
        (
            "target",
            text(target.map_or("", |target| target.name.as_str())),
        ),
        ("target_feature", text(feature)),
        ("target_shared", Datum::Flag(shared)),
        ("target_part", Datum::Flag(part)),
    ]
}

/// A method of the root named `root`; each parameter's address is `Workout.log_set(reps)`.
fn method_datum(root: &str, method: &ModelMethod, edit: Option<&str>) -> Datum {
    let receiver = match method.receiver {
        Receiver::Consumes => "consumes",
        _ => "changes",
    };
    let reach = &method.reach;
    record([
        ("name", text(&method.name)),
        ("receiver", text(receiver)),
        ("params", params_datum(root, &method.name, &method.params)),
        (
            "acts_on",
            text(reach.acts_on.as_deref().unwrap_or_default()),
        ),
        ("counts", text(reach.counts.as_deref().unwrap_or_default())),
        ("one_path", Datum::Flag(reach.path == MethodPath::OnOnePath)),
        ("returns", text(&method.returns)),
        ("error", text(&method.error)),
        (
            "error_variants",
            error_variants_datum(&method.error_variants),
        ),
        ("edit", Datum::Flag(edit == Some(method.name.as_str()))),
    ])
}

/// The root's constructor; with none, every part is empty.
fn constructor_datum(root: &str, constructor: Option<&ModelConstructor>) -> Datum {
    let Some(constructor) = constructor else {
        return record([
            ("name", text("")),
            ("params", Datum::List(Vec::new())),
            ("returns", text("")),
            ("error", text("")),
            ("error_variants", Datum::List(Vec::new())),
        ]);
    };
    record([
        ("name", text(&constructor.name)),
        (
            "params",
            params_datum(root, &constructor.name, &constructor.params),
        ),
        ("returns", text(&constructor.returns)),
        ("error", text(&constructor.error)),
        (
            "error_variants",
            error_variants_datum(&constructor.error_variants),
        ),
    ])
}

/// A function's parameters; each one's address is `Workout.log_set(reps)`, and its `part` is
/// the part of this aggregate whose id it is (`Entry` for `entry: EntryId`), empty otherwise.
fn params_datum(root: &str, function: &str, params: &[ModelParam]) -> Datum {
    let params = params
        .iter()
        .map(|param| {
            let part = param
                .target
                .as_ref()
                .filter(|target| target.is == TargetIs::PartOfThisAggregate)
                .map_or("", |target| target.name.as_str());
            let [target_name, target_feature, target_shared, target_part] =
                target_parts(param.target.as_ref());
            record([
                ("name", text(&param.name)),
                (
                    "address",
                    text(&format!("{root}.{function}({})", param.name)),
                ),
                ("role", text(role_word(param.role))),
                ("kind", text(&param.kind)),
                ("type", text(&param.type_text.written)),
                ("core", text(&param.type_text.core)),
                ("many", Datum::Flag(param.held == Held::Many)),
                (
                    "optional",
                    Datum::Flag(param.presence == Presence::Optional),
                ),
                target_name,
                target_feature,
                target_shared,
                target_part,
                ("part", text(part)),
            ])
        })
        .collect();
    Datum::List(params)
}

fn error_variants_datum(variants: &[ErrorVariant]) -> Datum {
    let variants = variants
        .iter()
        .map(|variant| {
            record([
                ("name", text(&variant.name)),
                ("has_data", Datum::Flag(variant.data == VariantData::Fields)),
            ])
        })
        .collect();
    Datum::List(variants)
}

fn problem_datum(problem: &ModelProblem) -> Datum {
    record([
        ("type", text(&problem.type_name)),
        ("field", text(&problem.field)),
        ("why", text(&problem.why)),
    ])
}

/// Kinds in use, each the record `{ kind }`: what `root.used_kinds` and `tables.used_kinds` hold.
pub fn used_kinds_datum(kinds: Vec<String>) -> Datum {
    Datum::List(
        kinds
            .iter()
            .map(|kind| record([("kind", text(kind))]))
            .collect(),
    )
}

/// The word a role is written with in the datum and on the screen.
pub fn role_word(role: Role) -> &'static str {
    match role {
        Role::Id => "id",
        Role::Owner => "owner",
        Role::Value => "value",
        Role::Reference => "reference",
        Role::Owned => "owned",
        Role::Position => "position",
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

/// A datum as JSON: text a string, a flag a boolean, a list an array, a record an object.
pub fn datum_json(datum: &Datum) -> serde_json::Value {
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
