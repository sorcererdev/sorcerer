//! The shape of a file's types, read through Rust's `queries/shapes.scm` and the `[shape]` table
//! of its `language.toml`: types, their fields with their type text, and the methods of their
//! inherent impls.

mod support;

use std::path::Path;

use spellbook::adapters::query_shapes::QueryShapes;
use spellbook::domain::file_shape::{
    FileShape, GenericArgs, Generics, MethodShape, Receiver, TypeForm, TypeShape, VariantData,
    Visibility, Wrapper,
};
use spellbook::ports::shapes::Shapes;
use support::*;

const WORKOUT: &str = r#"use crate::features::accounts::domain::user::UserId;
use crate::features::exercises::domain::exercise::ExerciseId;

crate::id_newtype!(WorkoutId);

pub struct Workout {
    id: WorkoutId,
    owner: UserId,
    performed_on: time::Date,
    notes: Option<String>,
    entries: Vec<Entry>,
}

pub struct Entry {
    exercise: ExerciseId,
    sets: Vec<Set>,
}

pub struct Set { reps: u32, weight: Weight }

pub struct Weight { value: f64, unit: Unit }

pub enum Unit { Kg, Lb }

pub enum WorkoutError { NoSuchEntry(usize), Closed { at: time::Date } }

impl Workout {
    pub fn add_entry(&mut self, exercise: ExerciseId) -> Result<(), WorkoutError> {
        todo!()
    }

    pub fn log_set(&mut self, entry: usize, reps: u32, weight: Weight) -> Result<(), WorkoutError> {
        todo!()
    }

    pub fn total_sets(&self) -> usize {
        0
    }

    fn private_helper(&mut self) {}
}

impl Entry {
    pub(crate) fn from_parts(exercise: ExerciseId, sets: Vec<Set>) -> Self {
        Entry { exercise, sets }
    }
}
"#;

fn read(file: &str, text: &str) -> Option<FileShape> {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".sorcerer")).unwrap();
    let wired = wired_at(dir.path());
    QueryShapes::new(&wired.grammars)
        .read(Path::new(file), text)
        .unwrap()
}

fn read_rust(text: &str) -> FileShape {
    read("src/features/workouts/domain/workout.rs", text).expect("Rust has shapes")
}

fn type_named<'s>(shape: &'s FileShape, name: &str) -> &'s TypeShape {
    shape
        .types
        .iter()
        .find(|found| found.name == name)
        .unwrap_or_else(|| panic!("no type {name} in {shape:#?}"))
}

fn fields_of(found: &TypeShape) -> Vec<(String, String)> {
    match &found.form {
        TypeForm::Struct(fields) => fields
            .iter()
            .map(|field| (field.name.clone(), field.type_text.written.clone()))
            .collect(),
        TypeForm::Enum(_) => panic!("{} is an enum", found.name),
    }
}

fn method<'s>(found: &'s TypeShape, name: &str) -> &'s MethodShape {
    found
        .methods
        .iter()
        .find(|method| method.name == name)
        .unwrap_or_else(|| panic!("no method {name} on {}", found.name))
}

#[test]
fn reads_types_fields_and_methods_of_the_design_example() {
    let shape = read_rust(WORKOUT);
    let names: Vec<&str> = shape
        .types
        .iter()
        .map(|found| found.name.as_str())
        .collect();
    assert_eq!(
        names,
        ["Workout", "Entry", "Set", "Weight", "Unit", "WorkoutError"]
    );

    let workout = type_named(&shape, "Workout");
    assert_eq!(workout.public, Visibility::Public);
    assert_eq!(workout.generic, Generics::None);
    assert_eq!(
        fields_of(workout),
        [
            ("id".to_string(), "WorkoutId".to_string()),
            ("owner".to_string(), "UserId".to_string()),
            ("performed_on".to_string(), "time::Date".to_string()),
            ("notes".to_string(), "Option<String>".to_string()),
            ("entries".to_string(), "Vec<Entry>".to_string()),
        ]
    );
    let methods: Vec<&str> = workout.methods.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(
        methods,
        ["add_entry", "log_set", "total_sets", "private_helper"]
    );

    let log_set = method(workout, "log_set");
    assert_eq!(log_set.public, Visibility::Public);
    assert_eq!(log_set.receiver, Receiver::Changes);
    let params: Vec<(&str, &str)> = log_set
        .params
        .iter()
        .map(|param| (param.name.as_str(), param.type_text.core.as_str()))
        .collect();
    assert_eq!(
        params,
        [("entry", "usize"), ("reps", "u32"), ("weight", "Weight")]
    );
    let (value, error) = log_set.result.as_ref().expect("a result");
    assert_eq!(value.written, "()");
    assert_eq!(error.core, "WorkoutError");
    assert_eq!(
        method(workout, "private_helper").public,
        Visibility::Private
    );

    let entry = type_named(&shape, "Entry");
    let from_parts = method(entry, "from_parts");
    assert_eq!(from_parts.public, Visibility::Private);
    assert_eq!(from_parts.receiver, Receiver::None);
    assert_eq!(from_parts.returns.as_ref().unwrap().written, "Self");

    let TypeForm::Enum(units) = &type_named(&shape, "Unit").form else {
        panic!("Unit is an enum");
    };
    let units: Vec<(&str, VariantData)> = units
        .iter()
        .map(|variant| (variant.name.as_str(), variant.data))
        .collect();
    assert_eq!(
        units,
        [("Kg", VariantData::None), ("Lb", VariantData::None)]
    );

    let TypeForm::Enum(errors) = &type_named(&shape, "WorkoutError").form else {
        panic!("WorkoutError is an enum");
    };
    let errors: Vec<(&str, VariantData)> = errors
        .iter()
        .map(|variant| (variant.name.as_str(), variant.data))
        .collect();
    assert_eq!(
        errors,
        [
            ("NoSuchEntry", VariantData::Fields),
            ("Closed", VariantData::Fields)
        ]
    );
}

#[test]
fn skips_types_inside_modules() {
    let shape = read_rust(
        r#"pub struct Workout { id: WorkoutId, entries: Vec<parts::Entry> }

mod parts {
    pub struct Entry { reps: u32 }
    impl Entry { pub fn bump(&mut self) {} }
}

#[cfg(test)]
mod tests {
    struct Fake { x: u32 }
    impl super::Workout { pub fn poke(&mut self) {} }
}

fn helper() {
    struct Local { y: u32 }
}
"#,
    );
    let names: Vec<&str> = shape
        .types
        .iter()
        .map(|found| found.name.as_str())
        .collect();
    assert_eq!(names, ["Workout"]);
    assert!(type_named(&shape, "Workout").methods.is_empty());
}

#[test]
fn marks_generic_types_and_methods() {
    let shape = read_rust(
        r#"pub struct Workout<T> { id: WorkoutId, extra: T }

impl<T> Workout<T> {
    pub fn change(&mut self) {}
}

pub struct Plan { id: PlanId, tags: HashMap<String, Tag>, entries: Vec<Option<Entry>> }

impl Plan {
    pub fn add<E: Into<Entry>>(&mut self, e: E) {}
}
"#,
    );
    let workout = type_named(&shape, "Workout");
    assert_eq!(workout.generic, Generics::Declared);
    assert!(workout.methods.is_empty(), "a generic impl is not read");

    let plan = type_named(&shape, "Plan");
    assert_eq!(plan.generic, Generics::None);
    let TypeForm::Struct(fields) = &plan.form else {
        panic!()
    };
    assert_eq!(fields[1].type_text.generic_args, GenericArgs::Unknown);
    assert_eq!(fields[1].type_text.core, "HashMap");
    assert_eq!(
        fields[2].type_text.wrappers,
        [Wrapper::Many, Wrapper::Optional]
    );
    assert_eq!(fields[2].type_text.generic_args, GenericArgs::None);

    let add = method(plan, "add");
    assert_eq!(add.generic, Generics::Declared);
    assert_eq!(add.params[0].name, "e");
    assert_eq!(add.params[0].type_text.core, "E");
}

#[test]
fn unwraps_option_vec_and_paths() {
    let shape = read_rust(
        r#"pub struct Workout {
    a: Option < Vec<Entry> >,
    b: time::Date,
    c: Vec<crate::x::ExerciseId>,
    d: Option<Entry>,
    e: String,
}

impl Workout {
    pub fn close(self) -> Result<Self, WorkoutError> { todo!() }
}
"#,
    );
    let workout = type_named(&shape, "Workout");
    let TypeForm::Struct(fields) = &workout.form else {
        panic!()
    };
    let read: Vec<(&str, &str, Vec<Wrapper>)> = fields
        .iter()
        .map(|field| {
            (
                field.type_text.written.as_str(),
                field.type_text.core.as_str(),
                field.type_text.wrappers.clone(),
            )
        })
        .collect();
    assert_eq!(
        read,
        [
            (
                "Option < Vec<Entry> >",
                "Entry",
                vec![Wrapper::Optional, Wrapper::Many]
            ),
            ("time::Date", "Date", vec![]),
            (
                "Vec<crate::x::ExerciseId>",
                "ExerciseId",
                vec![Wrapper::Many]
            ),
            ("Option<Entry>", "Entry", vec![Wrapper::Optional]),
            ("String", "String", vec![]),
        ]
    );
    let close = method(workout, "close");
    assert_eq!(close.receiver, Receiver::Consumes);
    let (value, error) = close.result.as_ref().expect("a result");
    assert!(value.is_itself(), "{value:?}");
    assert_eq!(error.core, "WorkoutError");
}

#[test]
fn reads_receivers() {
    let shape = read_rust(
        r#"pub struct Workout { id: WorkoutId }

impl Workout {
    pub fn a(&mut self) {}
    pub fn b(&self) {}
    pub fn c(self) -> Self { self }
    pub fn d(mut self) -> Self { self }
    pub fn e() -> Self { todo!() }
}
"#,
    );
    let workout = type_named(&shape, "Workout");
    let receivers: Vec<(&str, Receiver)> = workout
        .methods
        .iter()
        .map(|method| (method.name.as_str(), method.receiver))
        .collect();
    assert_eq!(
        receivers,
        [
            ("a", Receiver::Changes),
            ("b", Receiver::Reads),
            ("c", Receiver::Consumes),
            ("d", Receiver::Consumes),
            ("e", Receiver::None),
        ]
    );
}

#[test]
fn reads_tuple_struct_fields_by_position() {
    let shape = read_rust("pub struct Pair(pub u32, String);\n\npub struct Marker;\n");
    assert_eq!(
        fields_of(type_named(&shape, "Pair")),
        [
            ("0".to_string(), "u32".to_string()),
            ("1".to_string(), "String".to_string())
        ]
    );
    assert!(fields_of(type_named(&shape, "Marker")).is_empty());
}

#[test]
fn trait_impl_methods_are_not_read() {
    let shape = read_rust(
        r#"pub struct Workout { id: WorkoutId }

impl Default for Workout {
    fn default() -> Self { todo!() }
}

impl std::fmt::Display for Workout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { Ok(()) }
}
"#,
    );
    assert!(type_named(&shape, "Workout").methods.is_empty());
}

#[test]
fn a_language_without_shapes_reads_nothing() {
    assert!(read("src/app/workout.py", "class Workout:\n    pass\n").is_none());
    assert!(read("notes/readme.txt", "plain text\n").is_none());
}

fn field_visibility(found: &TypeShape) -> Vec<(String, Visibility)> {
    match &found.form {
        TypeForm::Struct(fields) => fields
            .iter()
            .map(|field| (field.name.clone(), field.public))
            .collect(),
        TypeForm::Enum(_) => panic!("{} is an enum", found.name),
    }
}

#[test]
fn field_visibility_is_read_rust() {
    let shape = read_rust(
        r#"pub struct Entry {
    pub exercise: ExerciseId,
    #[allow(dead_code)]
    pub sets: Vec<Set>,
    note: String,
    pub(crate) order: u32,
}

pub struct Pair(pub u32, String, #[allow(dead_code)] pub(crate) i64, #[allow(dead_code)] pub bool);
"#,
    );
    assert_eq!(
        field_visibility(type_named(&shape, "Entry")),
        [
            ("exercise".to_string(), Visibility::Public),
            ("sets".to_string(), Visibility::Public),
            ("note".to_string(), Visibility::Private),
            ("order".to_string(), Visibility::Private),
        ]
    );
    assert_eq!(
        field_visibility(type_named(&shape, "Pair")),
        [
            ("0".to_string(), Visibility::Public),
            ("1".to_string(), Visibility::Private),
            ("2".to_string(), Visibility::Private),
            ("3".to_string(), Visibility::Public),
        ]
    );
}

#[test]
fn a_type_knows_its_line() {
    let shape = read_rust(
        "// the workout\n\n#[derive(Debug)]\npub struct Workout {\n    id: WorkoutId,\n}\n",
    );
    assert_eq!(type_named(&shape, "Workout").line, 4);
}
