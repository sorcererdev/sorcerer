//! The shape of the types one file defines, as its language's `queries/shapes.scm` captures
//! them, with no language word in it: each type's name, its fields with their type text, and the
//! methods of its own impls, each with whether it is public. The domain model ([`crate::domain`]'s aggregate reading) is built
//! from this.
//!
//! What a type's text means (which wrapper makes a value optional, which receiver changes it)
//! comes from the language file's `[shape]` table, read into [`ShapeWords`]:
//!
//! ```toml
//! [shape]
//! optional       = "Option<{}>"
//! many           = "Vec<{}>"
//! result         = "Result<{}, {}>"
//! itself         = "Self"
//! path_separator = "::"
//! changes        = ["&mut self"]
//! consumes       = ["self", "mut self"]
//! public         = ["pub"]
//! ```

use sorcerer_core::domain::language::Language;

/// The types a file defines at its top level, in file order. Types inside a module or a
/// function are not here: only their names are kept, so a field that uses one can say where it
/// is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileShape {
    pub types: Vec<TypeShape>,
    /// The names of the types defined inside a module or a function, in file order.
    pub nested: Vec<String>,
    /// The paths the file imports, as written with spaces removed, in file order (from the
    /// language's `@import.path` captures).
    pub imports: Vec<String>,
    /// The language's words the types were read by, to write a type back in a sentence.
    pub words: ShapeWords,
}

/// One type the file defines: a struct with its fields, or an enum with its variants, and the
/// methods of every impl of it in the file that implements no trait and declares no generics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeShape {
    pub name: String,
    /// The line the type starts on, counted from 1. A `#[derive]` or comment above it does not
    /// count: `#[derive(Debug)]` on line 3 and `pub struct Workout` on line 4 gives 4.
    pub line: u32,
    pub public: Visibility,
    pub generic: Generics,
    pub form: TypeForm,
    pub methods: Vec<MethodShape>,
}

/// Whether a type, a method or a field is written with one of the language's `public` words. A
/// restricted visibility (one the table does not list) counts as private.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Public,
    Private,
}

/// Whether a type or a method declares generic parameters of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Generics {
    None,
    Declared,
}

/// What a type is made of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeForm {
    /// Fields in written order; a field read by position is named `0`, `1`, … in order.
    Struct(Vec<FieldShape>),
    /// Variants in written order.
    Enum(Vec<Variant>),
}

/// One variant of an enum, with the fields it holds (named, or by position `0`, `1`, …).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    pub name: String,
    pub data: VariantData,
    pub fields: Vec<FieldShape>,
}

/// Whether a variant holds fields (by name or by position) or is a bare name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariantData {
    None,
    Fields,
}

/// One field of a struct.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldShape {
    pub name: String,
    /// Whether the field is written with one of the language's `public` words: `pub reps: u32`
    /// is public, `reps: u32` and `pub(crate) reps: u32` are not.
    pub public: Visibility,
    pub type_text: TypeText,
}

/// One method of a type.
///
/// Example: a method `log_set` taking the receiver that changes the value, three parameters,
/// and returning the language's result of nothing or an error `WorkoutError` has
/// `receiver: Changes`, three `params`, and `result` holding the value and the error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MethodShape {
    pub name: String,
    pub public: Visibility,
    pub receiver: Receiver,
    /// The parameters after the receiver, in order.
    pub params: Vec<ParamShape>,
    /// The return type, when one is written.
    pub returns: Option<TypeText>,
    /// The value and the error, when the return type is the language's `result`.
    pub result: Option<(TypeText, TypeText)>,
    pub generic: Generics,
}

/// The value a method is called on, by the `[shape]` table's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Receiver {
    /// One of `changes`: the method changes the value in place.
    Changes,
    /// One of `consumes`: the method takes the value and gives a new one back.
    Consumes,
    /// Any other receiver: the method only reads the value.
    Reads,
    /// No receiver: a function of the type, such as a constructor.
    None,
}

/// One parameter of a method.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParamShape {
    pub name: String,
    pub type_text: TypeText,
}

/// A type as written, and what it is once the language's wrappers are taken off.
///
/// Examples, with Rust's `[shape]` table:
/// - `Option < Vec<Entry> >` has the wrappers `[Optional, Many]` and the core `Entry`;
/// - `time::Date` has no wrapper and the core `Date`;
/// - `HashMap<String, Tag>` has the core `HashMap` and generic arguments it cannot read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeText {
    /// Exactly as the file writes it.
    pub written: String,
    /// The last path segment after unwrapping, without generic arguments.
    pub core: String,
    /// The wrappers taken off, outermost first.
    pub wrappers: Vec<Wrapper>,
    pub generic_args: GenericArgs,
    pub names: Names,
}

/// A wrapper the language's `[shape]` table names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrapper {
    /// `optional`: the value may be absent.
    Optional,
    /// `many`: an ordered list of values.
    Many,
}

/// Whether the core still has generic arguments after the wrappers are taken off: such a type
/// cannot be read from its text alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenericArgs {
    None,
    Unknown,
}

/// Whether the core is the language's `itself` word, the type a method belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Names {
    ItsOwnType,
    AType,
}

impl TypeText {
    /// Reads a type as written by the language's words: whitespace is squeezed out, then the
    /// `optional` and `many` wrappers are taken off from the outside in, then the last path
    /// segment is kept.
    ///
    /// Example: with `optional = "Option<{}>"` and `many = "Vec<{}>"`, `Option < Vec<a::Entry> >`
    /// gives the wrappers `[Optional, Many]` and the core `Entry`.
    pub fn read(text: &str, words: &ShapeWords) -> TypeText {
        let squeezed = squeezed(text);
        let (wrappers, inner) = unwrapped(&squeezed, words, Vec::new());
        let (path, generic_args) = match inner.find('<') {
            Some(open) => (&inner[..open], GenericArgs::Unknown),
            None => (inner, GenericArgs::None),
        };
        let core = last_segment(path, &words.path_separator).to_string();
        let names = match core == words.itself {
            true => Names::ItsOwnType,
            false => Names::AType,
        };
        TypeText {
            written: text.trim().to_string(),
            core,
            wrappers,
            generic_args,
            names,
        }
    }

    /// The type as written with its whitespace squeezed out, as sentences quote it.
    ///
    /// Example: `HashMap<String, Tag>` gives `HashMap<String,Tag>`.
    pub fn squeezed(&self) -> String {
        squeezed(&self.written)
    }

    /// Whether the type is the language's `itself` word, with nothing wrapped around it.
    pub fn is_itself(&self) -> bool {
        self.names == Names::ItsOwnType
            && self.wrappers.is_empty()
            && self.generic_args == GenericArgs::None
    }
}

/// The wrappers around a squeezed type, outermost first, and what is inside them all.
fn unwrapped<'t>(
    text: &'t str,
    words: &ShapeWords,
    outside: Vec<Wrapper>,
) -> (Vec<Wrapper>, &'t str) {
    let wrapped = [
        (Wrapper::Optional, &words.optional),
        (Wrapper::Many, &words.many),
    ]
    .into_iter()
    .find_map(
        |(wrapper, pattern)| match pattern_holes(pattern, text)?.as_slice() {
            [inner] => Some((wrapper, *inner)),
            _ => None,
        },
    );
    match wrapped {
        Some((wrapper, inner)) => unwrapped(inner, words, [outside, vec![wrapper]].concat()),
        None => (outside, text),
    }
}

/// The last segment of a path, by the language's separator.
///
/// Example: with `::`, `crate::x::ExerciseId` gives `ExerciseId`.
fn last_segment<'t>(path: &'t str, separator: &str) -> &'t str {
    match separator.is_empty() {
        true => path,
        false => path.rsplit(separator).next().unwrap_or(path),
    }
}

/// The language file's `[shape]` table: the words that say what a type's text means. Every
/// pattern and word is kept with whitespace squeezed out, as types are compared.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShapeWords {
    pub optional: String,
    pub many: String,
    pub result: String,
    pub itself: String,
    pub path_separator: String,
    pub changes: Vec<String>,
    pub consumes: Vec<String>,
    pub public: Vec<String>,
    /// The type of a place in a list (`usize` in Rust); empty when the language names none.
    pub position: String,
}

impl ShapeWords {
    /// The `[shape]` table of a language; `None` when it has none. A key left out matches
    /// nothing (no wrapper, no receiver that changes).
    pub fn of(language: &Language) -> Option<ShapeWords> {
        let table = language.rest.get("shape")?.as_table()?;
        let text = |key: &str| {
            table
                .get(key)
                .and_then(|value| value.as_str())
                .map(squeezed)
                .unwrap_or_default()
        };
        let texts = |key: &str| -> Vec<String> {
            table
                .get(key)
                .and_then(|value| value.as_array())
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item.as_str())
                        .map(squeezed)
                        .collect()
                })
                .unwrap_or_default()
        };
        Some(ShapeWords {
            optional: text("optional"),
            many: text("many"),
            result: text("result"),
            itself: text("itself"),
            path_separator: text("path_separator"),
            changes: texts("changes"),
            consumes: texts("consumes"),
            public: texts("public"),
            position: text("position"),
        })
    }

    /// The receiver a method's receiver text is, or [`Receiver::None`] when it has none. Each
    /// of `changes` and `consumes` is a pattern, whitespace squeezed out, whose `{}` stands for
    /// any name.
    ///
    /// Example: with `changes = ["&mut self", "&'{} mut self"]`, `& mut self` and `&'a mut self`
    /// are [`Receiver::Changes`] and `&self` is [`Receiver::Reads`].
    pub fn receiver(&self, written: Option<&str>) -> Receiver {
        let Some(written) = written.map(squeezed) else {
            return Receiver::None;
        };
        let matches_one = |patterns: &[String]| {
            patterns
                .iter()
                .any(|pattern| pattern_holes(pattern, &written).is_some())
        };
        if matches_one(&self.changes) {
            Receiver::Changes
        } else if matches_one(&self.consumes) {
            Receiver::Consumes
        } else {
            Receiver::Reads
        }
    }

    /// Whether a written visibility is one of the `public` words; no visibility is private.
    pub fn visibility(&self, written: Option<&str>) -> Visibility {
        match written.map(squeezed) {
            Some(written) if self.public.contains(&written) => Visibility::Public,
            _ => Visibility::Private,
        }
    }

    /// A type written with the `many` wrapper around it.
    ///
    /// Example: with `many = "Vec<{}>"`, `Entry` gives `Vec<Entry>`.
    pub fn many_of(&self, core: &str) -> String {
        self.many.replace("{}", core)
    }

    /// A type written with the `optional` wrapper around it.
    ///
    /// Example: with `optional = "Option<{}>"`, `Entry` gives `Option<Entry>`.
    pub fn optional_of(&self, core: &str) -> String {
        self.optional.replace("{}", core)
    }

    /// The value and the error of a return type that is the language's `result`.
    ///
    /// Example: with `result = "Result<{}, {}>"`, `Result<Self, WorkoutError>` gives `Self` and
    /// `WorkoutError`; `usize` gives `None`.
    pub fn result_of(&self, returns: &TypeText) -> Option<(TypeText, TypeText)> {
        match pattern_holes(&self.result, &squeezed(&returns.written))?.as_slice() {
            [value, error] => Some((TypeText::read(value, self), TypeText::read(error, self))),
            _ => None,
        }
    }
}

/// The text without any whitespace, as types and words are compared.
fn squeezed(text: &str) -> String {
    text.split_whitespace().collect()
}

/// What fills each `{}` of a squeezed pattern in a squeezed text, or `None` when the text is not
/// the pattern. Each filling is a non-empty, balanced stretch (`<…>`, `(…)`, `[…]` closed in
/// it), and the pattern's text between them is found outside any bracket.
///
/// Example: `Result<{},{}>` over `Result<Vec<A>,E>` gives `Vec<A>` and `E`; `Option<{}>` over
/// `Option<A>B<C>` gives `None`.
fn pattern_holes<'t>(pattern: &str, text: &'t str) -> Option<Vec<&'t str>> {
    if pattern.is_empty() {
        return None;
    }
    let mut pieces = pattern.split("{}");
    let rest = text.strip_prefix(pieces.next()?)?;
    let pieces: Vec<&str> = pieces.collect();
    holes_after(&pieces, rest, Vec::new())
}

/// The fillings of the holes before each remaining piece of a pattern.
fn holes_after<'t>(pieces: &[&str], rest: &'t str, found: Vec<&'t str>) -> Option<Vec<&'t str>> {
    let Some((piece, later)) = pieces.split_first() else {
        return rest.is_empty().then_some(found);
    };
    let end = match later.is_empty() {
        true => rest.strip_suffix(piece).map(str::len)?,
        false => outside_brackets(rest, piece)?,
    };
    let filling = &rest[..end];
    if filling.is_empty() || !balanced(filling) {
        return None;
    }
    holes_after(
        later,
        &rest[end + piece.len()..],
        [found, vec![filling]].concat(),
    )
}

/// Where `piece` first starts in the text outside any bracket.
fn outside_brackets(text: &str, piece: &str) -> Option<usize> {
    let mut depth = 0i32;
    for (at, character) in text.char_indices() {
        if depth == 0 && text[at..].starts_with(piece) {
            return Some(at);
        }
        depth += bracket_step(character);
    }
    None
}

/// Whether every bracket the text opens it closes, and none closes before it opens.
fn balanced(text: &str) -> bool {
    let depth = text.chars().try_fold(0i32, |depth, character| {
        let next = depth + bracket_step(character);
        (next >= 0).then_some(next)
    });
    depth == Some(0)
}

fn bracket_step(character: char) -> i32 {
    match character {
        '<' | '(' | '[' => 1,
        '>' | ')' | ']' => -1,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words() -> ShapeWords {
        ShapeWords {
            optional: "Maybe<{}>".into(),
            many: "List<{}>".into(),
            result: "Outcome<{},{}>".into(),
            itself: "This".into(),
            path_separator: ".".into(),
            changes: vec!["inout".into()],
            consumes: vec!["owned".into()],
            public: vec!["open".into()],
            position: "Index".into(),
        }
    }

    #[test]
    fn wrappers_come_off_outside_in() {
        let read = TypeText::read("Maybe< List<a.Entry> >", &words());
        assert_eq!(read.wrappers, [Wrapper::Optional, Wrapper::Many]);
        assert_eq!(read.core, "Entry");
        assert_eq!(read.written, "Maybe< List<a.Entry> >");
        assert_eq!(read.generic_args, GenericArgs::None);
    }

    #[test]
    fn other_generic_arguments_are_unknown() {
        let read = TypeText::read("Map<Text, Tag>", &words());
        assert_eq!(read.core, "Map");
        assert_eq!(read.generic_args, GenericArgs::Unknown);
        assert!(read.wrappers.is_empty());
    }

    #[test]
    fn a_result_splits_at_its_own_comma() {
        let returns = TypeText::read("Outcome<Map<A, B>, Oops>", &words());
        let (value, error) = words().result_of(&returns).unwrap();
        assert_eq!(value.written, "Map<A,B>");
        assert_eq!(error.core, "Oops");
        assert!(
            words()
                .result_of(&TypeText::read("Count", &words()))
                .is_none()
        );
        let itself = TypeText::read("Outcome<This, Oops>", &words());
        assert!(words().result_of(&itself).unwrap().0.is_itself());
    }

    #[test]
    fn unbalanced_text_is_not_a_pattern() {
        assert_eq!(pattern_holes("Maybe<{}>", "Maybe<A>B<C>"), None);
        assert_eq!(pattern_holes("Maybe<{}>", "Maybe<>"), None);
        assert_eq!(pattern_holes("", "A"), None);
    }

    #[test]
    fn receivers_and_visibility_read_by_the_words() {
        assert_eq!(words().receiver(Some("in out")), Receiver::Changes);
        assert_eq!(words().receiver(Some("owned")), Receiver::Consumes);
        assert_eq!(words().receiver(Some("borrowed")), Receiver::Reads);
        assert_eq!(words().receiver(None), Receiver::None);
        assert_eq!(words().visibility(Some("open")), Visibility::Public);
        assert_eq!(words().visibility(Some("open(crate)")), Visibility::Private);
        assert_eq!(words().visibility(None), Visibility::Private);
    }
}
