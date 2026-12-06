//! The shape of a file's types, read with the language's own query captures (see
//! `sorcerer_core::domain::captures`): `shapes.scm`'s `@shape.*`, `@field.*`, `@method.*` and
//! `@param.*`. Captures are grouped by which node holds which: a field belongs to the type around
//! it, a parameter to the method around it, and a method to the type its impl names. Anything
//! inside a `@shape.nested` node (a module's body, a function's body) is left out. Nothing here
//! names a language or a node kind.

use std::collections::BTreeMap;
use std::path::Path;

use sorcerer_core::Result;
use sorcerer_core::domain::captures::{
    CapturedMatch, Captures, FIELD, FIELD_NAME, FIELD_PUBLIC, FIELD_TYPE, IMPORT_PATH, METHOD,
    METHOD_GENERICS, METHOD_NAME, METHOD_OF, METHOD_PUBLIC, METHOD_RECEIVER, METHOD_RETURNS, PARAM,
    PARAM_NAME, PARAM_TYPE, SHAPE_GENERICS, SHAPE_NAME, SHAPE_NESTED, SHAPE_PUBLIC, SHAPE_TYPE,
    SHAPE_VARIANT, SHAPE_VARIANT_DATA, SHAPE_VARIANT_NAME, SHAPE_VARIANTS,
};
use sorcerer_core::domain::language::Loaded;
use tree_sitter::Node;

use crate::domain::file_shape::{
    FieldShape, FileShape, Generics, MethodShape, ParamShape, ShapeWords, TypeForm, TypeShape,
    TypeText, Variant, VariantData,
};
use crate::ports::grammars::Grammars;
use crate::ports::shapes::Shapes;

/// The shapes over a set of grammars: the wiring's own, or a borrowed one in a test.
pub struct QueryShapes<G> {
    grammars: G,
}

impl<G: Grammars> QueryShapes<G> {
    pub fn new(grammars: G) -> QueryShapes<G> {
        QueryShapes { grammars }
    }
}

impl<G: Grammars> Shapes for QueryShapes<G> {
    fn read(&self, file: &Path, text: &str) -> Result<Option<FileShape>> {
        let Some(loaded) = self.grammars.for_path(file)? else {
            return Ok(None);
        };
        let Some(words) = ShapeWords::of(&loaded.language) else {
            return Ok(None);
        };
        if !captures_shapes(&loaded) {
            return Ok(None);
        }
        let Some(tree) = loaded.parse(text)? else {
            return Ok(None);
        };
        let captures = Captures::of(&loaded, &tree, text);
        let reading = ShapeReading::new(captures.matches(), text, &words);
        Ok(Some(reading.file_shape()))
    }
}

/// Whether any of the language's queries captures a type.
fn captures_shapes(loaded: &Loaded) -> bool {
    loaded
        .queries
        .iter()
        .any(|(_, query)| query.capture_names().contains(&SHAPE_TYPE))
}

/// One node a pattern is about (a type, a variant, a field, a method, a parameter) with every
/// capture of every match that holds it, by capture name.
struct Captured<'t> {
    node: Node<'t>,
    parts: BTreeMap<String, Node<'t>>,
}

/// One file's captures, read into its shape.
struct ShapeReading<'r, 't> {
    matches: &'r [CapturedMatch<'t>],
    text: &'r str,
    words: &'r ShapeWords,
    nested: Vec<Node<'t>>,
}

/// The top-level captures of one file, by what they are about.
struct TopLevel<'t> {
    variants: Vec<Captured<'t>>,
    fields: Vec<Captured<'t>>,
    methods: Vec<Captured<'t>>,
    receivers: Vec<Captured<'t>>,
    params: Vec<Captured<'t>>,
}

impl<'r, 't> ShapeReading<'r, 't> {
    fn new(matches: &'r [CapturedMatch<'t>], text: &'r str, words: &'r ShapeWords) -> Self {
        let nested = matches
            .iter()
            .flatten()
            .filter(|(name, _)| name == SHAPE_NESTED)
            .map(|(_, node)| *node)
            .collect();
        ShapeReading {
            matches,
            text,
            words,
            nested,
        }
    }

    /// Every top-level type, with the variants, fields and methods that belong to it.
    fn file_shape(&self) -> FileShape {
        let top = TopLevel {
            variants: self.anchored(SHAPE_VARIANT),
            fields: self.anchored(FIELD),
            methods: self.anchored(METHOD),
            receivers: self.anchored(METHOD_RECEIVER),
            params: self.anchored(PARAM),
        };
        let types = self
            .anchored(SHAPE_TYPE)
            .iter()
            .map(|found| self.type_shape(found, &top))
            .collect();
        FileShape {
            types,
            nested: self.nested_type_names(),
            imports: self.imports(),
            words: self.words.clone(),
        }
    }

    /// The paths the file imports at its top level, squeezed, in file order.
    fn imports(&self) -> Vec<String> {
        let mut found: Vec<(usize, String)> = self
            .matches
            .iter()
            .flatten()
            .filter(|(name, node)| name == IMPORT_PATH && !self.is_nested(*node))
            .map(|(_, node)| {
                let written: String = self.node_text(*node).split_whitespace().collect();
                (node.start_byte(), written)
            })
            .collect();
        found.sort();
        found.dedup();
        found.into_iter().map(|(_, path)| path).collect()
    }

    /// The names of the types inside a nested part, in file order, each once.
    fn nested_type_names(&self) -> Vec<String> {
        let mut found: Vec<(usize, String)> = self
            .matches
            .iter()
            .filter_map(|one_match| {
                let (_, node) = one_match.iter().find(|(name, _)| name == SHAPE_TYPE)?;
                let (_, name) = one_match.iter().find(|(name, _)| name == SHAPE_NAME)?;
                self.is_nested(*node)
                    .then(|| (node.start_byte(), self.node_text(*name).to_string()))
            })
            .collect();
        found.sort();
        found.dedup();
        found.into_iter().map(|(_, name)| name).collect()
    }

    /// The nodes captured under `anchor` outside every nested part, in file order, each with
    /// the captures of all the matches that hold it.
    fn anchored(&self, anchor: &str) -> Vec<Captured<'t>> {
        let mut found: Vec<Captured<'t>> = Vec::new();
        for one_match in self.matches {
            let Some((_, node)) = one_match.iter().find(|(name, _)| name == anchor) else {
                continue;
            };
            if self.is_nested(*node) {
                continue;
            }
            let parts = one_match.iter().map(|(name, part)| (name.clone(), *part));
            match found.iter_mut().find(|known| known.node.id() == node.id()) {
                Some(known) => known.parts.extend(parts),
                None => found.push(Captured {
                    node: *node,
                    parts: parts.collect(),
                }),
            }
        }
        found.sort_by_key(|captured| captured.node.start_byte());
        found
    }

    fn is_nested(&self, node: Node<'t>) -> bool {
        self.nested.iter().any(|outer| holds(*outer, node))
    }

    fn type_shape(&self, found: &Captured<'t>, top: &TopLevel<'t>) -> TypeShape {
        let name = self.part_text(found, SHAPE_NAME).unwrap_or_default();
        let form = match found.parts.contains_key(SHAPE_VARIANTS) {
            true => TypeForm::Enum(self.variants_of(found, top)),
            false => TypeForm::Struct(self.fields_of(found, top)),
        };
        let methods = top
            .methods
            .iter()
            .filter(|method| self.part_text(method, METHOD_OF).as_deref() == Some(&name))
            .map(|method| self.method_shape(method, top))
            .collect();
        TypeShape {
            public: self
                .words
                .visibility(self.part_text(found, SHAPE_PUBLIC).as_deref()),
            generic: generics_of(found, SHAPE_GENERICS),
            line: found.node.start_position().row as u32 + 1,
            name,
            form,
            methods,
        }
    }

    fn variants_of(&self, found: &Captured<'t>, top: &TopLevel<'t>) -> Vec<Variant> {
        top.variants
            .iter()
            .filter(|variant| holds(found.node, variant.node))
            .map(|variant| Variant {
                name: self
                    .part_text(variant, SHAPE_VARIANT_NAME)
                    .unwrap_or_default(),
                data: match variant.parts.contains_key(SHAPE_VARIANT_DATA) {
                    true => VariantData::Fields,
                    false => VariantData::None,
                },
                fields: self.named_by_place(
                    top.fields
                        .iter()
                        .filter(|field| holds(variant.node, field.node)),
                ),
            })
            .collect()
    }

    /// The fields directly in a struct (a variant's fields are the variant's), a field by
    /// position named by its place among them: `0`, `1`, ….
    fn fields_of(&self, found: &Captured<'t>, top: &TopLevel<'t>) -> Vec<FieldShape> {
        let own = top.fields.iter().filter(|field| {
            holds(found.node, field.node)
                && !top
                    .variants
                    .iter()
                    .any(|variant| holds(variant.node, field.node))
        });
        self.named_by_place(own)
    }

    /// Fields with their names and visibility, one read by position named by its place among
    /// them.
    fn named_by_place<'c>(&self, fields: impl Iterator<Item = &'c Captured<'t>>) -> Vec<FieldShape>
    where
        't: 'c,
    {
        fields
            .scan(0usize, |by_position, field| {
                let name = self.part_text(field, FIELD_NAME).unwrap_or_else(|| {
                    *by_position += 1;
                    (*by_position - 1).to_string()
                });
                Some(FieldShape {
                    name,
                    public: self
                        .words
                        .visibility(self.part_text(field, FIELD_PUBLIC).as_deref()),
                    type_text: self.type_text(field, FIELD_TYPE),
                })
            })
            .collect()
    }

    fn method_shape(&self, method: &Captured<'t>, top: &TopLevel<'t>) -> MethodShape {
        let receiver = top
            .receivers
            .iter()
            .find(|receiver| holds(method.node, receiver.node))
            .map(|receiver| self.node_text(receiver.node));
        // A receiver written with its type (`self: &mut Self`) is a parameter node too.
        let params = top
            .params
            .iter()
            .filter(|param| holds(method.node, param.node))
            .filter(|param| {
                !top.receivers
                    .iter()
                    .any(|receiver| receiver.node.id() == param.node.id())
            })
            .map(|param| ParamShape {
                name: self.part_text(param, PARAM_NAME).unwrap_or_default(),
                type_text: self.type_text(param, PARAM_TYPE),
            })
            .collect();
        let returns = method
            .parts
            .get(METHOD_RETURNS)
            .map(|node| TypeText::read(self.node_text(*node), self.words));
        MethodShape {
            name: self.part_text(method, METHOD_NAME).unwrap_or_default(),
            public: self
                .words
                .visibility(self.part_text(method, METHOD_PUBLIC).as_deref()),
            receiver: self.words.receiver(receiver),
            params,
            result: returns
                .as_ref()
                .and_then(|returns| self.words.result_of(returns)),
            returns,
            generic: generics_of(method, METHOD_GENERICS),
        }
    }

    fn type_text(&self, found: &Captured<'t>, capture: &str) -> TypeText {
        let written = self.part_text(found, capture).unwrap_or_default();
        TypeText::read(&written, self.words)
    }

    fn part_text(&self, found: &Captured<'t>, capture: &str) -> Option<String> {
        found
            .parts
            .get(capture)
            .map(|node| self.node_text(*node).to_string())
    }

    fn node_text(&self, node: Node<'t>) -> &'r str {
        &self.text[node.byte_range()]
    }
}

/// Whether the outer node holds the inner one (a node holds itself).
fn holds(outer: Node<'_>, inner: Node<'_>) -> bool {
    outer.start_byte() <= inner.start_byte() && inner.end_byte() <= outer.end_byte()
}

fn generics_of(found: &Captured<'_>, capture: &str) -> Generics {
    match found.parts.contains_key(capture) {
        true => Generics::Declared,
        false => Generics::None,
    }
}
