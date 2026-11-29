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
