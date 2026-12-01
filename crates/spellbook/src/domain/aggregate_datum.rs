//! An aggregate as a template and `--json` read it: one record of text, flags and lists (see
//! `model_schema` for its parts), built from what [`Aggregate::read`] found.

use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::domain::template_blocks::Datum;

use crate::domain::aggregate::{
    Aggregate, Held, HeldReference, ModelField, ModelForm, ModelMethod, ModelProblem, ModelType,
    ModelVariant, Presence, Role, Stored, TargetFound,
};
use crate::domain::file_shape::{Receiver, VariantData};

impl Aggregate {
    /// The model as a template reads it: a record of the root's name, feature, file, id, owner,
    /// `shared`, its `types` (root first, each with `parent`, `fields`, `values`, `owns`,
    /// `references`), the root's own `fields`, `values`, `owns` and `references`,
    /// `all_references` (each with `in` and `variant`, an enum variant's fields included),
    /// `methods` and `problems`.
    ///
    /// Example: `{= for t in root.types =}{= t.name =} {= end =}` over the design example writes
    /// `Workout Entry Set Weight Unit `.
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
                Datum::List(
                    self.methods
                        .iter()
                        .map(|method| method_datum(&self.name, method))
                        .collect(),
                ),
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
    let target_feature = match target.map(|target| &target.found) {
        Some(TargetFound::In(feature)) => feature.as_str(),
        _ => "",
    };
    let written = target.is_some_and(|target| target.found != TargetFound::NotWritten);
    let stored = target.is_some_and(|target| target.stored == Stored::Yes);
    record([
        ("name", text(&field.name)),
        ("address", text(&format!("{holder}.{}", field.name))),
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

/// A method of the root named `root`; each parameter's address is `Workout.log_set(reps)`.
fn method_datum(root: &str, method: &ModelMethod) -> Datum {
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
                (
                    "address",
                    text(&format!("{root}.{}({})", method.name, param.name)),
                ),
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
