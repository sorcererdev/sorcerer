//! A copy of bistro with a `listing` generator: a list input `fields` read by the pattern
//! `{name}:{kind}:{target?}`, its kinds checked against `tables.toml`, and a template that writes
//! one attribute per field.

use tempfile::TempDir;

use super::bistro_fixtures::{bistro_project, write_file, write_generator};

pub const LISTING_TOML: &str = r#"name     = "Listing"
summary  = "A class with one attribute per field"
language = "python"

[inputs.model]
type   = "ident"
prompt = "The model"

[inputs.fields]
type    = "list"
item    = "{name}:{kind}:{target?}"
keys_of = { kind = "kinds" }
prompt  = "The fields, name:kind (price:int,notes:text?)"

[[edits]]
create   = "src/bistro/{= model|snake =}.py"
template = "listing.py.dt"
"#;

pub const LISTING_PY: &str = "class {= model|pascal =}:\n    {= for f in fields =}\n    {= f.name =}: {= kinds[f.kind].py =}{= if f.optional =} | None{= end =}\n    {= end =}\n";

pub const TABLES_TOML: &str =
    "[kinds.text]\npy = \"str\"\n\n[kinds.int]\npy = \"int\"\n\n[kinds.ref]\npy = \"int\"\n";

/// Where a project keeps its lookup tables.
pub const TABLES_PATH: &str = ".sorcerer/spellbook/tables.toml";

/// bistro with the `listing` generator and its tables.
pub fn bistro_with_listing() -> TempDir {
    let dir = bistro_project();
    write_generator(
        dir.path(),
        "listing",
        LISTING_TOML,
        &[("listing.py.dt", LISTING_PY)],
    );
    write_file(dir.path(), TABLES_PATH, TABLES_TOML);
    dir
}

/// A generator with one input of each kind the editors' form draws: a query enum that takes new
/// names, an ident, an ident whose default follows the one before, a fixed enum, and a list
/// whose `kind` is a lookup key and whose `extra` suggests words and a query.
pub const SHAPE_TOML: &str = r#"name     = "Shape"
language = "python"

[inputs.feature]
type      = "enum"
one_of    = "features"
allow_new = true
label     = "Feature"
help      = "The feature it belongs to"

[inputs.model]
type  = "ident"
label = "Model"
help  = "One thing the table holds"

[inputs.plural]
type    = "ident"
label   = "Plural"
help    = "The table's name"
default = "{= model|plural =}"

[inputs.style]
type    = "enum"
choices = ["plain", "fancy"]
default = "plain"
prompt  = "The look"

[inputs.fields]
type    = "list"
item    = "{name}:{kind}:{extra?}"
keys_of = { kind = "kinds" }
label   = "Fields"
help    = "The columns, name:kind"

[inputs.fields.parts.extra]
help    = "unique, or for a ref the table it points to"
suggest = ["unique", "query:features"]

[query.features]
glob  = "src/f/*/routes.py"
value = "parent folder"

[[edits]]
create = "src/f/{= feature =}/{= plural =}.py"
text   = ""
"#;

/// bistro with the `shape` generator, the lookup tables, and two features (`accounts`,
/// `billing`).
pub fn bistro_with_shape() -> TempDir {
    let dir = bistro_project();
    write_generator(dir.path(), "shape", SHAPE_TOML, &[]);
    write_file(dir.path(), TABLES_PATH, TABLES_TOML);
    write_file(dir.path(), "src/f/accounts/routes.py", "import os\n");
    write_file(dir.path(), "src/f/billing/routes.py", "import os\n");
    dir
}

/// A generator whose list of fields is written for the form: each part labelled, a `target` that
/// only a `ref` has (and that must name an existing model), a word flag `unique` for the kinds
/// that can be unique, and the built-in `optional` given words. Its kinds carry a `label` column.
pub const FIELDS_TOML: &str = r#"name     = "Table"
language = "python"

[inputs.model]
type  = "ident"
label = "Model"

[inputs.fields]
type    = "list"
item    = "{name}:{kind}:{target?}"
keys_of = { kind = "kinds" }
label   = "Fields"
help    = "The fields each model has, one per row."

[inputs.fields.parts.name]
label = "Name"
help  = "What the field is called, such as title or due_on."

[inputs.fields.parts.kind]
label = "Kind"
help  = "What the field holds."

[inputs.fields.parts.target]
label        = "Points to"
help         = "The table this field refers to, such as projects."
applies_when = { kind = "ref" }
must_exist   = { query = "tables", made_by = "crud", when = { kind = "ref" } }

[inputs.fields.flags.unique]
word         = "unique"
label        = "Unique"
help         = "No two of your rows may have the same value here."
applies_when = { kind = ["text", "int"] }

[inputs.fields.flags.optional]
label = "Optional"
help  = "The field may be left empty."

[query.tables]
glob    = "src/bistro/booking/models/*.py"
exclude = ["src/bistro/booking/models/__init__.py"]
value   = "stem"

[[edits]]
create   = "src/bistro/{= model|snake =}.py"
template = "table.py.dt"
"#;

pub const TABLE_PY: &str = "class {= model|pascal =}:\n    {= for f in fields =}\n    {= f.name =}: {= kinds[f.kind].py =}{= if f.optional =} | None{= end =}{= if f.unique =}  # unique{= end =}\n    {= end =}\n";

pub const LABELLED_TABLES_TOML: &str = "[kinds.text]\npy = \"str\"\nlabel = \"text: words\"\n\n\
[kinds.int]\npy = \"int\"\nlabel = \"int: a whole number\"\n\n\
[kinds.bool]\npy = \"bool\"\nlabel = \"bool: yes or no\"\n\n\
[kinds.ref]\npy = \"int\"\nlabel = \"reference: points to a row in another table\"\n";

/// bistro with the `table` generator and labelled kinds.
pub fn bistro_with_fields() -> TempDir {
    let dir = bistro_project();
    write_generator(
        dir.path(),
        "table",
        FIELDS_TOML,
        &[("table.py.dt", TABLE_PY)],
    );
    write_file(dir.path(), TABLES_PATH, LABELLED_TABLES_TOML);
    dir
}
