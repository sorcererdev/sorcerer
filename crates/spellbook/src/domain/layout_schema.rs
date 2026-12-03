//! The parts of a table layout a template reads, as a table: what `TableLayout::datum` builds,
//! written down so a template is checked against it when its generator loads (see
//! `model_schema` for the model's).

use crate::domain::model_schema::{KIND_IN_USE, Part, Schema};

/// A column of a table. Its `kind` is a key of the kinds table (`{= kinds[c.kind].sqlite =}`);
/// `under_variant` says its field sits in an enum's variant, itself or through a value around it.
pub const COLUMN: Schema = Schema {
    called: "a column of",
    parts: &[
        ("address", Part::Value),
        ("core", Part::Value),
        ("field", Part::Value),
        ("kind", Part::KindKey),
        ("name", Part::Value),
        ("nullable", Part::Flag),
        ("optional", Part::Flag),
        ("part", Part::Value),
        ("refers_to", Part::Value),
        ("role", Part::Value),
        ("target", Part::Value),
        ("target_column", Part::Value),
        ("under_variant", Part::Flag),
        ("variant", Part::Value),
        ("within", Part::Value),
    ],
};

/// A value inlined into a table: the field, its address (what a change to how it is kept
/// names), the value's type, whether the field is written optional, its own name (`part`), the
/// value around it (`within`) and the variant it is in, and whether all its columns may be empty
/// (`nullable`).
pub const INLINED: Schema = Schema {
    called: "an inlined value of",
    parts: &[
        ("address", Part::Value),
        ("field", Part::Value),
        ("nullable", Part::Flag),
        ("optional", Part::Flag),
        ("part", Part::Value),
        ("type", Part::Value),
        ("variant", Part::Value),
        ("within", Part::Value),
    ],
};

/// One table on the way from the root down to a table's parent.
pub const PATH_STEP: Schema = Schema {
    called: "a step of a path of",
    parts: &[
        ("name", Part::Value),
        ("parent_column", Part::Value),
        ("position", Part::Value),
    ],
};

/// One table.
pub const TABLE: Schema = Schema {
    called: "a table of",
    parts: &[
        ("address", Part::Value),
        ("columns", Part::List(&COLUMN)),
        ("depth", Part::Value),
        ("field", Part::Value),
        ("inlined", Part::List(&INLINED)),
        ("key", Part::Record(&COLUMN)),
        ("many", Part::Flag),
        ("name", Part::Value),
        ("optional", Part::Flag),
        ("parent", Part::Value),
        ("parent_column", Part::Value),
        ("part", Part::Value),
        ("path", Part::List(&PATH_STEP)),
        ("position", Part::Value),
        ("type", Part::Value),
        ("variant", Part::Value),
        ("within", Part::Value),
    ],
};

/// The layout itself, as a tables input binds it.
pub const LAYOUT: Schema = Schema {
    called: "",
    parts: &[
        ("has_lists", Part::Flag),
        ("has_parts", Part::Flag),
        ("root_table", Part::Value),
        ("shared", Part::Flag),
        ("tables", Part::List(&TABLE)),
        ("used_kinds", Part::List(&KIND_IN_USE)),
    ],
};
