//! The parts of the model a template reads after a root input, as a table: what
//! `Aggregate::datum` builds, written down so a generator's template is checked against it when
//! the generator loads (`{= t.colour =}` is refused there, not when someone generates).
//!
//! The model is a record (the root) whose parts are values (text), flags or lists of smaller
//! records (its types, their fields, its methods, their parameters). A template reaches a list's
//! records only by walking it: `{= for t in root.types =}{= for f in t.fields =}{= f.kind =}`.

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

    /// The kind of record a list part holds, when the part is a list.
    ///
    /// Example: `ROOT.list_of("types")` is [`TYPE`]; `ROOT.list_of("name")` is `None`.
    pub fn list_of(&self, name: &str) -> Option<&'static Schema> {
        match self.part(name) {
            Some(Part::List(inner)) => Some(inner),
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

/// One type of the aggregate: the root or an owned type, with the type and field that hold it.
pub const TYPE: Schema = Schema {
    called: "a type of",
    parts: &[
        ("depth", Part::Value),
        ("fields", Part::List(&FIELD)),
        ("form", Part::Value),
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

/// A parameter of a changing method.
pub const PARAM: Schema = Schema {
    called: "a parameter of",
    parts: &[
        ("address", Part::Value),
        ("core", Part::Value),
        ("kind", Part::KindKey),
        ("name", Part::Value),
        ("role", Part::Value),
        ("type", Part::Value),
    ],
};

/// A public method of the root that changes it.
pub const METHOD: Schema = Schema {
    called: "a method of",
    parts: &[
        ("error", Part::Value),
        ("name", Part::Value),
        ("params", Part::List(&PARAM)),
        ("receiver", Part::Value),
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

/// The model itself, as a root input binds it.
pub const ROOT: Schema = Schema {
    called: "",
    parts: &[
        ("all_references", Part::List(&REFERENCE)),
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
        ("values", Part::List(&FIELD)),
    ],
};
