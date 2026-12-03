//! The parts of the model a template reads after a root input, as a table: what
//! `Aggregate::datum` builds, written down so a generator's template is checked against it when
//! the generator loads (`{= t.colour =}` is refused there, not when someone generates).
//!
//! The model is a record (the root) whose parts are values (text), flags or lists of smaller
//! records (its types, their fields, its methods, their parameters), or one smaller record (its
//! constructor). A template reaches a list's records only by walking it:
//! `{= for t in root.types =}{= for f in t.fields =}{= f.kind =}`, and a record's by its parts:
//! `{= root.constructor.name =}`.

/// One kind of record in the model: what a sentence calls it, and its parts by name, sorted.
///
/// Example: [`TYPE`] is called "a type of", so a problem reads "a type of `root` has depth,
/// fields, …".
#[derive(Debug)]
pub struct Schema {
    /// The words before the input's name in a sentence ("a type of"); empty for the root itself.
    pub called: &'static str,
    pub parts: &'static [(&'static str, Part)],
}

/// One part of a record.
#[derive(Debug)]
pub enum Part {
    /// Text: written or tested, never walked.
    Value,
    /// A flag (yes or no): tested with `{= if … =}`, never written.
    Flag,
    /// A list of records of this kind, walked by a loop.
    List(&'static Schema),
    /// One record of this kind, reached by its parts (`root.constructor.name`).
    Record(&'static Schema),
    /// Text that is a key of `model.toml`'s kinds table, or empty: a template may look a row
    /// up with it (`{= kinds[f.kind].rust =}`). Written or tested like any text.
    KindKey,
}

impl Schema {
    /// The part with this name, when the record has one.
    pub fn part(&self, name: &str) -> Option<&Part> {
        self.parts
            .iter()
            .find(|(part, _)| *part == name)
            .map(|(_, part)| part)
    }

    /// Every part's name, in order.
    pub fn part_names(&self) -> Vec<&'static str> {
        self.parts.iter().map(|(name, _)| *name).collect()
    }

    /// The names of the parts that are text (a kind's key among them), in order: what a loop
    /// may keep `distinct`.
    ///
    /// Example: for [`VARIANT`], `["name"]`.
    pub fn text_part_names(&self) -> Vec<&'static str> {
        self.parts
            .iter()
            .filter(|(_, part)| matches!(part, Part::Value | Part::KindKey))
            .map(|(name, _)| *name)
            .collect()
    }

    /// The kind of record a list part holds, when the part is a list.
    ///
    /// Example: `ROOT.list_of("types")` is [`TYPE`]; `ROOT.list_of("name")` is `None`.
    pub fn list_of(&self, name: &str) -> Option<&'static Schema> {
        match self.part(name) {
            Some(Part::List(inner)) => Some(inner),
            _ => None,
        }
    }

    /// The kind of record a record part is, when the part is one.
    ///
    /// Example: `ROOT.record_of("constructor")` is [`CONSTRUCTOR`].
    pub fn record_of(&self, name: &str) -> Option<&'static Schema> {
        match self.part(name) {
            Some(Part::Record(inner)) => Some(inner),
            _ => None,
        }
    }

    /// What a sentence calls a record of this kind reached from a root input.
    ///
    /// Example: for the input `root`, [`ROOT`] is "`root`" and [`FIELD`] "a field of `root`".
    pub fn called_in(&self, input: &str) -> String {
        match self.called {
            "" => format!("`{input}`"),
            called => format!("{called} `{input}`"),
        }
    }
}

/// A field of a type: a value, an owned type, a reference, the id or the owner. Its `address`
/// is the type and the field (`Set.reps`), what a sentence about it names.
pub const FIELD: Schema = Schema {
    called: "a field of",
    parts: &[
        ("address", Part::Value),
        ("core", Part::Value),
        ("kind", Part::KindKey),
        ("many", Part::Flag),
        ("name", Part::Value),
        ("optional", Part::Flag),
        ("role", Part::Value),
        ("stored", Part::Flag),
        ("target", Part::Value),
        ("target_feature", Part::Value),
        ("target_part", Part::Flag),
        ("target_shared", Part::Flag),
        ("type", Part::Value),
        ("written", Part::Flag),
    ],
};

/// A reference anywhere in the aggregate: a field, `in`, the type that holds it, and `variant`,
/// the enum variant it is in (empty for a type's own field).
pub const REFERENCE: Schema = Schema {
    called: "a reference of",
    parts: &[
        ("address", Part::Value),
        ("core", Part::Value),
        ("in", Part::Value),
        ("kind", Part::Value),
        ("many", Part::Flag),
        ("name", Part::Value),
        ("optional", Part::Flag),
        ("role", Part::Value),
        ("stored", Part::Flag),
        ("target", Part::Value),
        ("target_feature", Part::Value),
        ("target_part", Part::Flag),
        ("target_shared", Part::Flag),
        ("type", Part::Value),
        ("variant", Part::Value),
        ("written", Part::Flag),
    ],
};

/// A variant of an enum type.
pub const VARIANT: Schema = Schema {
    called: "a variant of",
    parts: &[("name", Part::Value), ("with_data", Part::Flag)],
};

/// A part named in a path down the aggregate (a type's `id_path`).
pub const PART_NAME: Schema = Schema {
    called: "a part above",
    parts: &[("name", Part::Value)],
};

/// One type of the aggregate: the root or an owned type, with the type and field that hold it.
pub const TYPE: Schema = Schema {
    called: "a type of",
    parts: &[
        ("depth", Part::Value),
        ("fields", Part::List(&FIELD)),
        ("form", Part::Value),
        ("id_path", Part::List(&PART_NAME)),
        ("many", Part::Flag),
        ("name", Part::Value),
        ("optional", Part::Flag),
        ("owns", Part::List(&FIELD)),
        ("parent", Part::Value),
        ("parent_field", Part::Value),
        ("references", Part::List(&FIELD)),
        ("values", Part::List(&FIELD)),
        ("variants", Part::List(&VARIANT)),
    ],
};

/// A parameter of a changing method or of the constructor. A reference has its `target`, the
/// target's feature and whether it is shared; the three are empty (or no) otherwise. `part` is
/// the part of this aggregate whose id it is, empty otherwise.
pub const PARAM: Schema = Schema {
    called: "a parameter of",
    parts: &[
        ("address", Part::Value),
        ("core", Part::Value),
        ("kind", Part::KindKey),
        ("many", Part::Flag),
        ("name", Part::Value),
        ("optional", Part::Flag),
        ("part", Part::Value),
        ("role", Part::Value),
        ("target", Part::Value),
        ("target_feature", Part::Value),
        ("target_part", Part::Flag),
        ("target_shared", Part::Flag),
        ("type", Part::Value),
    ],
};

/// A variant of an error enum defined in the root's file.
pub const ERROR_VARIANT: Schema = Schema {
    called: "an error variant of",
    parts: &[("has_data", Part::Flag), ("name", Part::Value)],
};

/// A public method of the root that changes it; `edit` is whether it is the edit method
/// (`model.toml`'s `edit`). `acts_on` is the part it acts on (empty: the root), `counts` the
/// list its one position counts in (empty: none, or not clear) and `one_path` whether its ids
/// and position can all be read where that part is shown (see `aggregate_paths`).
pub const METHOD: Schema = Schema {
    called: "a method of",
    parts: &[
        ("acts_on", Part::Value),
        ("counts", Part::Value),
        ("edit", Part::Flag),
        ("error", Part::Value),
        ("error_variants", Part::List(&ERROR_VARIANT)),
        ("name", Part::Value),
        ("one_path", Part::Flag),
        ("params", Part::List(&PARAM)),
        ("receiver", Part::Value),
        ("returns", Part::Value),
    ],
};

/// The function that makes a new root (`model.toml`'s `constructor`). Every part is empty when
/// the root has none: test `{= if root.constructor.name =}`.
pub const CONSTRUCTOR: Schema = Schema {
    called: "the constructor of",
    parts: &[
        ("error", Part::Value),
        ("error_variants", Part::List(&ERROR_VARIANT)),
        ("name", Part::Value),
        ("params", Part::List(&PARAM)),
        ("returns", Part::Value),
    ],
};

/// Something in the aggregate that was not understood.
pub const PROBLEM: Schema = Schema {
    called: "a problem of",
    parts: &[
        ("field", Part::Value),
        ("type", Part::Value),
        ("why", Part::Value),
    ],
};

/// A kind in use: a key of the kinds table (`{= kinds[k.kind].import =}`).
pub const KIND_IN_USE: Schema = Schema {
    called: "a kind used by",
    parts: &[("kind", Part::KindKey)],
};

/// The model itself, as a root input binds it.
pub const ROOT: Schema = Schema {
    called: "",
    parts: &[
        ("all_references", Part::List(&REFERENCE)),
        ("constructor", Part::Record(&CONSTRUCTOR)),
        ("edit", Part::Value),
        ("feature", Part::Value),
        ("fields", Part::List(&FIELD)),
        ("file", Part::Value),
        ("id", Part::Value),
        ("methods", Part::List(&METHOD)),
        ("name", Part::Value),
        ("owner", Part::Value),
        ("owns", Part::List(&FIELD)),
        ("problems", Part::List(&PROBLEM)),
        ("references", Part::List(&FIELD)),
        ("shared", Part::Flag),
        ("types", Part::List(&TYPE)),
        ("used_kinds", Part::List(&KIND_IN_USE)),
        ("values", Part::List(&FIELD)),
    ],
};
