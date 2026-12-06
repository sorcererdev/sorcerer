//! A project shaped like sisyphus for the domain model: a `workouts` feature whose aggregate is
//! design §6.1's `Workout`, a shared `exercises` root, an excluded `accounts` feature, the pack's
//! kinds and its `model.toml`.

use tempfile::TempDir;

use super::{write_file, write_generator};

pub const MODEL_TOML: &str = r#"roots     = "src/features/{feature}/domain/*.rs"
exclude   = ["src/features/accounts/**", "**/mod.rs", "**/*_test.rs"]
id        = "{= name =}Id"
reference = "{= target =}Id"
owner     = "UserId"
kinds     = { table = "kinds", type = "rust", also = "accepts", suffix = "suffix" }
rebuild   = "from_parts"
stored    = "src/features/{= feature =}/ports/{= name|snake =}_repo.rs"
constructor = "new"
edit        = "edit"

[tables]
table    = "{= name|snake|plural =}"
list     = "{= parent|snake =}_{= field =}"
id       = "id"
parent   = "{= parent|snake =}_id"
position = "position"
column   = "{= field =}{= suffix =}"
inline   = "{= field =}_{= part =}"
tag      = "{= field|snake =}_kind"
variant  = "{= variant|snake =}_{= part =}"
value    = "value"
names    = "snake"
kinds    = { id = "ref", position = "int", variant = "text", owner = "user" }
judgement     = "inline"
owner_on      = "root"
child_key     = "surrogate"
ordered_lists = true
"#;

pub const KINDS_TOML: &str = r#"[kinds.text]
suffix  = ""
sqlite  = "TEXT"
rust    = "String"
accepts = "&str"
sample  = "String::new()"

[kinds.int]
suffix  = ""
sqlite  = "INTEGER"
rust    = "i64"
accepts = "i32 u32 i16 u16 u8 u64 usize"
sample  = "5"

[kinds.float]
suffix  = ""
sqlite  = "REAL"
rust    = "f64"
accepts = "f32"
sample  = "82.5"

[kinds.bool]
suffix  = ""
sqlite  = "INTEGER"
rust    = "bool"
accepts = ""
sample  = "true"

[kinds.date]
suffix  = ""
sqlite  = "TEXT"
rust    = "time::Date"
accepts = ""
sample  = "time::macros::date!(2026 - 11 - 27)"

[kinds.user]
suffix  = "_id"
sqlite  = "INTEGER"
rust    = ""
accepts = ""
sample  = ""

[kinds.ref]
suffix  = "_id"
sqlite  = "TEXT"
rust    = ""
accepts = ""
sample  = ""
"#;

pub const WORKOUT_RS: &str = r#"use crate::features::accounts::domain::user::UserId;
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

pub struct Set {
    reps: u32,
    weight: Weight,
}

pub struct Weight {
    value: f64,
    unit: Unit,
}

pub enum Unit {
    Kg,
    Lb,
}

pub enum WorkoutError {
    NoSuchEntry,
    BadReps(u32),
}

impl Workout {
    pub fn new(owner: UserId, performed_on: time::Date, notes: Option<String>) -> Self {
        todo!()
    }

    pub(crate) fn from_parts(
        id: WorkoutId,
        owner: UserId,
        performed_on: time::Date,
        notes: Option<String>,
        entries: Vec<Entry>,
    ) -> Self {
        Workout { id, owner, performed_on, notes, entries }
    }

    pub fn add_entry(&mut self, exercise: ExerciseId) -> Result<(), WorkoutError> {
        todo!()
    }

    pub fn log_set(&mut self, entry: usize, reps: u32, weight: Weight) -> Result<(), WorkoutError> {
        todo!()
    }

    pub fn edit(&mut self, performed_on: time::Date, notes: Option<String>) {
        todo!()
    }

    pub fn total_sets(&self) -> usize {
        0
    }
}

impl Entry {
    pub(crate) fn from_parts(exercise: ExerciseId, sets: Vec<Set>) -> Self {
        Entry { exercise, sets }
    }
}

impl Set {
    pub(crate) fn from_parts(reps: u32, weight: Weight) -> Self {
        Set { reps, weight }
    }
}

impl Weight {
    pub(crate) fn from_parts(value: f64, unit: Unit) -> Self {
        Weight { value, unit }
    }
}
"#;

pub const EXERCISE_RS: &str = r#"crate::id_newtype!(ExerciseId);

pub struct Exercise {
    id: ExerciseId,
    name: String,
    muscle_group: Option<String>,
}

impl Exercise {
    pub(crate) fn from_parts(id: ExerciseId, name: String, muscle_group: Option<String>) -> Self {
        Exercise { id, name, muscle_group }
    }

    pub fn rename(&mut self, name: String) {
        self.name = name;
    }
}
"#;

pub const USER_RS: &str = r#"crate::id_newtype!(UserId);

pub struct User {
    id: UserId,
    email: String,
}
"#;

/// The sisyphus-like project, as a temporary folder.
pub fn model_project() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write_file(root, ".sorcerer/spellbook/model.toml", MODEL_TOML);
    write_file(root, ".sorcerer/spellbook/tables.toml", KINDS_TOML);
    write_file(root, "src/features/workouts/domain/workout.rs", WORKOUT_RS);
    write_file(
        root,
        "src/features/workouts/domain/mod.rs",
        "pub mod workout;\n",
    );
    write_file(
        root,
        "src/features/exercises/domain/exercise.rs",
        EXERCISE_RS,
    );
    write_file(root, "src/features/accounts/domain/user.rs", USER_RS);
    dir
}

/// A generator whose one input is a root, and whose template walks the root's types.
pub const PEEK_TOML: &str = r#"name     = "Peek"
language = "rust"

[inputs.root]
type   = "enum"
one_of = "roots"
label  = "Root"
help   = "The aggregate to read"

[[edits]]
create   = "peek/{= root|snake =}.txt"
template = "peek.txt.dt"
"#;

pub const PEEK_TXT: &str =
    "{= root.name|snake =}: {= for t in root.types =}{= t.name =}{= end =}\n";

/// The sisyphus-like project with the `peek` generator.
pub fn model_project_with_peek() -> TempDir {
    let dir = model_project();
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", PEEK_TXT)]);
    dir
}

/// A file holding two roots, so it is not an aggregate.
pub const TWO_ROOTS_PATH: &str = "src/features/plans/domain/plan.rs";
pub const TWO_ROOTS_RS: &str =
    "pub struct Plan { id: PlanId }\n\npub struct Routine { id: RoutineId }\n";

/// A second `Exercise` root, in the feature `catalog`.
pub const CATALOG_EXERCISE_PATH: &str = "src/features/catalog/domain/exercise.rs";
pub const CATALOG_EXERCISE_RS: &str = "pub struct Exercise { id: ExerciseId }\n\nimpl Exercise { pub fn from_parts() -> Self { todo!() } }\n";

/// A generator that stores an aggregate: a root input, a tables input over it, and one template
/// that walks the tables and their columns.
pub const STOW_TOML: &str = r#"name     = "Stow"
language = "rust"

[inputs.root]
type   = "enum"
one_of = "roots"
label  = "Root"
help   = "The aggregate to store"

[inputs.tables]
type  = "tables"
of    = "root"
label = "Tables"
help  = "The tables the aggregate is kept in"

[[edits]]
create   = "stow/{= root_feature =}/{= root|snake =}.txt"
template = "stow.txt.dt"
"#;

pub const STOW_TXT: &str = "{= for t in tables.tables =}{= t.name =}:{= for c in t.columns =} {= c.name =} {= kinds[c.kind].sqlite =}{= end =}\n{= end =}";

/// Where Exercise's repository is, so a reference to Exercise can be laid out.
pub const EXERCISE_REPO_PATH: &str = "src/features/exercises/ports/exercise_repo.rs";

/// The sisyphus-like project with Exercise's repository written and the `stow` generator.
pub fn model_project_with_stow() -> TempDir {
    let dir = model_project();
    write_file(
        dir.path(),
        EXERCISE_REPO_PATH,
        "pub trait ExerciseRepo {}\n",
    );
    write_generator(dir.path(), "stow", STOW_TOML, &[("stow.txt.dt", STOW_TXT)]);
    dir
}

/// A generator that writes one file per ticked method of a root, like the pack's use cases: a
/// root, who may change a shared root (asked only for a shared one, remembered), the methods
/// as tick boxes (remembered; the edit method is never offered), a lifecycle file written once,
/// a create written only when the root has a constructor and may be changed, and a file per
/// ticked method.
pub const VERBS_TOML: &str = r#"name     = "Verbs"
language = "rust"

[inputs.root]
type   = "enum"
one_of = "roots"
label  = "Root"

[inputs.writes]
type       = "enum"
choices    = ["any-signed-in", "read-only"]
default    = "any-signed-in"
label      = "Who may change it"
asked_when = { root_shared = "true" }
remember   = true

[inputs.methods]
type     = "picks"
of       = "root"
from     = "methods"
unless   = "edit"
made     = "verbs/{= root_feature =}/{= item|snake =}.txt"
remember = true
label    = "Methods"

[[edits]]
create    = "verbs/{= root_feature =}/find.txt"
text      = "find\n"
on_exists = "skip"

[[edits]]
create     = "verbs/{= root_feature =}/create.txt"
text       = "create\n"
on_exists  = "skip"
when_input = { writes = ["any-signed-in", ""], root_has_constructor = ["true"] }

[[edits]]
create   = "verbs/{= root_feature =}/{= item|snake =}.txt"
template = "verb.txt.dt"
each     = "methods"
"#;

pub const VERB_TXT: &str = "{= item.name =}({= for p in item.params =}{= p.name =}{= if not loop.last =}, {= end =}{= end =}){= for v in item.error_variants =} {= v.name =}{= end =}\n";

/// The sisyphus-like project with the `verbs` generator.
pub fn model_project_with_verbs() -> TempDir {
    let dir = model_project();
    write_generator(
        dir.path(),
        "verbs",
        VERBS_TOML,
        &[("verb.txt.dt", VERB_TXT)],
    );
    dir
}

/// `Exercise` with a constructor, so a create is written for it.
pub fn exercise_with_new() -> String {
    EXERCISE_RS.replace(
        "    pub fn rename",
        "    pub fn new(name: String) -> Self {\n        todo!()\n    }\n\n    pub fn rename",
    )
}

pub const EXERCISE_PATH: &str = "src/features/exercises/domain/exercise.rs";

/// A record of `Workout` holding remembered choices, as the plan writes it.
pub fn workout_record_with(choices: &str) -> String {
    format!("root    = \"Workout\"\nfeature = \"workouts\"\n\n[shape]\nlines = []\n\n{choices}")
}

pub const WORKOUT_RECORD_PATH: &str = ".sorcerer/spellbook/records/workouts.workout.toml";
pub const EXERCISE_RECORD_PATH: &str = ".sorcerer/spellbook/records/exercises.exercise.toml";

/// A generator like the pack's use-case tests: one Rust file per ticked method, each with one
/// hole named after its method whose instruction lists the method's error variants.
pub const REFUSE_TOML: &str = r#"name     = "Refuse"
language = "rust"

[inputs.root]
type   = "enum"
one_of = "roots"
label  = "Root"

[inputs.methods]
type  = "picks"
of    = "root"
from  = "methods"
label = "Methods"

[holes."refuse_{= item|snake =}"]
guide = "refusals"

[[edits]]
create   = "refuse/{= root_feature =}/{= item|snake =}.rs"
template = "refuse.rs.dt"
each     = "methods"
"#;

pub const REFUSE_RS: &str = "fn {= item.name =}_refuses() {\n    {= ? refuse_{= item|snake =}: block | set up a saved {= root.name =} and the input for which {= item.name =} refuses with{= for v in item.error_variants =} {= v.name =}{= end =} =}\n    {= ? setup: block | anything else =}\n}\n";

/// The sisyphus-like project with the `refuse` generator and its guide.
pub fn model_project_with_refuse(template: &str) -> TempDir {
    let dir = model_project();
    write_generator(
        dir.path(),
        "refuse",
        REFUSE_TOML,
        &[("refuse.rs.dt", template)],
    );
    write_file(
        dir.path(),
        ".sorcerer/spellbook/generators/refuse/guidance/refusals.md",
        "# Refusals\n",
    );
    dir
}

/// A two-step sequence over the `peek` and `stow` generators: peek's file, then stow's with no
/// hole open.
pub const STASH_TOML: &str = r#"name    = "Stash"
summary = "Peek at a root, then stow it"
over    = "roots"
input   = "root"

[[steps]]
name      = "Peek"
generator = "peek"
done      = { exists = ["peek/{= root|snake =}.txt"] }

[[steps]]
name      = "Stow"
generator = "stow"
done      = { exists = ["stow/{= root_feature =}/{= root|snake =}.txt"], holes = "none" }
"#;

/// Where the `stash` sequence lives in a project.
pub const STASH_PATH: &str = ".sorcerer/spellbook/sequences/stash.toml";

/// The sisyphus-like project with `peek`, `stow` and the `stash` sequence over them.
pub fn model_project_with_stash() -> TempDir {
    let dir = model_project_with_stow();
    write_generator(dir.path(), "peek", PEEK_TOML, &[("peek.txt.dt", PEEK_TXT)]);
    write_file(dir.path(), STASH_PATH, STASH_TOML);
    dir
}

/// Peek's file for Workout.
pub const PEEK_FILE: &str = "peek/workout.txt";
/// Stow's file for Workout.
pub const STOW_FILE: &str = "stow/workouts/workout.txt";
/// Workout's record.
pub const WORKOUT_RECORD: &str = ".sorcerer/spellbook/records/workouts.workout.toml";

/// The stash sequence with this check (and timeout) on its second step, both steps' files
/// written for Workout.
pub fn stash_checked_by(command: &[String], timeout_secs: u64) -> TempDir {
    let dir = model_project_with_stash();
    let check = toml::Value::Array(command.iter().cloned().map(toml::Value::String).collect());
    write_file(
        dir.path(),
        STASH_PATH,
        &STASH_TOML.replace(
            "holes = \"none\" }",
            &format!("holes = \"none\" }}\ncheck = {check}\ntimeout = {timeout_secs}"),
        ),
    );
    write_file(dir.path(), PEEK_FILE, "workout\n");
    write_file(dir.path(), STOW_FILE, "workouts: id\n");
    dir
}

/// The stash sequence with a step done by hand before it: the root's file and its test file,
/// checked by a command, and `peek` named as the generator that starts a new root.
pub const HAND_STASH_TOML: &str = r#"name    = "Stash"
summary = "Write a root, peek at it, then stow it"
over    = "roots"
input   = "root"
start   = "peek"

[[steps]]
name    = "Domain model"
id      = "domain-model"
done    = { exists = ["{= root_file =}", "src/features/{= root_feature =}/domain/{= root|snake =}_test.rs"] }
check   = CHECK
timeout = 30

[[steps]]
name      = "Peek"
generator = "peek"
done      = { exists = ["peek/{= root|snake =}.txt"] }

[[steps]]
name      = "Stow"
generator = "stow"
done      = { exists = ["stow/{= root_feature =}/{= root|snake =}.txt"], holes = "none" }
"#;

/// Workout's test file, which the step done by hand names.
pub const WORKOUT_TEST_FILE: &str = "src/features/workouts/domain/workout_test.rs";

/// The sisyphus-like project with `peek`, `stow` and the stash sequence whose first step is done
/// by hand, checked by `command`.
pub fn model_project_with_hand_stash(command: &[String]) -> TempDir {
    let dir = model_project_with_stash();
    let check = toml::Value::Array(command.iter().cloned().map(toml::Value::String).collect());
    write_file(
        dir.path(),
        STASH_PATH,
        &HAND_STASH_TOML.replace("CHECK", &check.to_string()),
    );
    dir
}

/// A third root, in the feature `routines`.
pub const ROUTINE_PATH: &str = "src/features/routines/domain/routine.rs";
pub const ROUTINE_RS: &str = "pub struct Routine {\n    id: RoutineId,\n    name: String,\n}\n";
/// A generator like the pack's persistence: a root, its tables, and one owned Rust file that
/// lists the tables, its `use` lines in the order rustfmt keeps them.
pub const KEEP_TOML: &str = r#"name     = "Keep"
language = "rust"

[inputs.root]
type   = "enum"
one_of = "roots"
label  = "Root"

[inputs.tables]
type  = "tables"
of    = "root"
label = "Tables"

[[edits]]
create   = "src/features/{= root_feature =}/adapters/{= root|snake =}_rows.rs"
template = "rows.rs.dt"
owned    = true
"#;

pub const ROWS_RS: &str = "//! The tables of one {= root.name|snake =}.\n\nuse crate::shared::repo::RepoError;\nuse std::collections::BTreeMap;\n\npub fn tables() -> Vec<&'static str> {\n    vec![{= for t in tables.tables =}\"{= t.name =}\", {= end =}]\n}\n\npub fn columns(table: &str) -> &'static [&'static str] {\n    match table {\n{= for t in tables.tables =}        \"{= t.name =}\" => &[{= for c in t.columns =}\"{= c.name =}\", {= end =}],\n{= end =}        _ => &[],\n    }\n}\n\npub fn refused() -> RepoError {\n    RepoError::Corrupt(\"{= root.name =}\".into())\n}\n\npub fn none() -> BTreeMap<String, String> {\n    BTreeMap::new()\n}\n";

pub const ROWS_PATH: &str = "src/features/workouts/adapters/workout_rows.rs";
pub const OWNED_TOML: &str = ".sorcerer/spellbook/owned.toml";
pub const TEMPLATE_PATH: &str = ".sorcerer/spellbook/generators/keep/templates/rows.rs.dt";
pub const HEADER: &str = "// spellbook:owned by keep. Edits are lost: spellbook sync writes this file again (template .sorcerer/spellbook/generators/keep/templates/rows.rs.dt, inputs in .sorcerer/spellbook/owned.toml).";

/// The model project with Exercise stored and the `keep` generator.
pub fn keep_project() -> tempfile::TempDir {
    let dir = model_project_with_stow();
    write_generator(dir.path(), "keep", KEEP_TOML, &[("rows.rs.dt", ROWS_RS)]);
    dir
}

/// The model project with Workout's rows file written by `keep` (with no change to its
/// tables), planned and applied as `spellbook new` would.
pub fn kept_project() -> TempDir {
    use spellbook::ports::generators::Generators;
    let dir = keep_project();
    let wired = super::wired_at(dir.path());
    let generator = wired.generators.named("keep").unwrap().unwrap();
    let given = spellbook::domain::inputs::Given(
        [("root", "Workout"), ("tables", "")]
            .into_iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect(),
    );
    let plan = spellbook::usecases::plan_generation::plan_generation(
        &wired.plan_deps(),
        &generator,
        &given,
    )
    .unwrap();
    spellbook::usecases::apply_plan::apply_plan(
        &wired.apply_deps(),
        plan,
        spellbook::usecases::apply_plan::ChangesLanded::NotYet,
    )
    .unwrap();
    dir
}

/// The stash project with 300 more roots, `Thing0` to `Thing299`, each in a feature of its own
/// (`src/features/f299/domain/thing299.rs`).
pub fn model_project_with_hundreds_of_roots() -> TempDir {
    let dir = model_project_with_stash();
    for number in 0..300 {
        write_file(
            dir.path(),
            &format!("src/features/f{number}/domain/thing{number}.rs"),
            &format!("pub struct Thing{number} {{\n    id: Thing{number}Id,\n}}\n"),
        );
    }
    dir
}

/// A generator that makes a new root: its one input names it, its one file is the root's type.
pub const BEGIN_TOML: &str = r#"name     = "Begin"
language = "rust"

[inputs.name]
type   = "ident"
prompt = "The new root"

[[edits]]
create   = "src/features/routines/domain/{= name|snake =}.rs"
template = "begin.rs.dt"
"#;

pub const BEGIN_RS: &str =
    "pub struct {= name|pascal =} {\n    id: {= name|pascal =}Id,\n    name: String,\n}\n";

/// The stash project with a `begin` generator that the stash sequence names as its `start`.
pub fn model_project_with_begin() -> TempDir {
    let dir = model_project_with_stash();
    write_generator(
        dir.path(),
        "begin",
        BEGIN_TOML,
        &[("begin.rs.dt", BEGIN_RS)],
    );
    write_file(
        dir.path(),
        STASH_PATH,
        &STASH_TOML.replace(
            "input   = \"root\"\n",
            "input   = \"root\"\nstart   = \"begin\"\n",
        ),
    );
    dir
}
