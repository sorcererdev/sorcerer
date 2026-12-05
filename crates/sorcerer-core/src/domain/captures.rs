//! What a language's query files capture in one file: the only way the engine looks at a
//! grammar's tree. A grammar's node kinds and field names stay in the queries; the code reads
//! the capture names below, which every language that wants the feature writes.
//!
//! | capture | written in | what it marks |
//! |---|---|---|
//! | `@definition.<kind>`, `@name` | `tags.scm` (and `impls.scm`) | a definition and its name |
//! | `@reference.call`, `@name` | `tags.scm` (and `calls.scm`) | a call (or a struct literal) and the name it calls; written on several sibling nodes of one match (a head and the selectors after it), the run from the first to the last |
//! | `@function.outer`, `@class.outer` | `textobjects.scm` | a whole definition, decorators or attributes included; written on several sibling nodes of one match (a doc, a signature, the definition), the run from the first to the last |
//! | `@function.inner`, `@class.inner` | `textobjects.scm` | a definition's body: the block, or the items inside it |
//! | `@statement.outer` | `textobjects.scm` | one statement of a block |
//! | `@parameter.inner` | `textobjects.scm` | one item of a bracketed list |
//! | `@comment.outer` | `textobjects.scm` | a comment |
//! | `@import.path` | `imports.scm` | what an import names |
//! | `@placeholder` | `placeholders.scm` | a statement that does nothing yet (`pass`, `todo!()`) |
//! | `@docstring` | `docstrings.scm` | a string that documents the file |
//! | `@preamble` | `preamble.scm` | a line that heads the file before its imports (a package or namespace line) |
//! | `@parameters`, `@arguments` | `lists.scm` | a definition's parameter list, a call's argument list |
//! | `@prose`, `@heading` | `prose.scm` | a paragraph, a heading: where lackey cuts paragraphs |
//! | `@shape.type`, `@shape.name`, `@shape.public`, `@shape.generics` | `shapes.scm` | a type (struct or enum), its name, its visibility, its generic parameters |
//! | `@shape.variants`, `@shape.variant`, `@shape.variant.name`, `@shape.variant.data` | `shapes.scm` | an enum's list of variants, one variant, its name, the fields it holds |
//! | `@field`, `@field.name`, `@field.public`, `@field.type` | `shapes.scm` | a field, its name (none for a field by position), its visibility, its type |
//! | `@method`, `@method.of`, `@method.name`, `@method.public`, `@method.receiver`, `@method.generics`, `@method.returns` | `shapes.scm` | a function in an impl of no trait, the type it is for, its name, visibility, receiver, generic parameters and return type |
//! | `@param`, `@param.name`, `@param.type` | `shapes.scm` | a function's parameter, its name, its type |
//! | `@shape.nested` | `shapes.scm` | a part of the file that is not its top level (a module's body, a function's body) |
//! | `@annotation`, `@annotated` | `annotations.scm` | an attribute, decorator or annotation, and the item it marks |
//! | `@test`, `@test.name` | `tests.scm` | a test and its name (no shipped language has this file: a pack or the project adds it) |
//! | `@test.group`, `@test.group.name` | `tests.scm` | what groups tests (a `describe`, a test class, a module of tests) and its name |
//!
//! A definition, an outer or a call capture written on several nodes of one match is one
//! [`NodeRun`]: from the first of those nodes to the last (see `node_run`). Every other capture
//! written twice is two captures.
//!
//! A language without one of these files simply has no such capture: the feature that reads it
//! finds nothing (no comments, no placeholders), it does not guess.

use tree_sitter::{Node, QueryCursor, StreamingIterator, Tree};

use crate::domain::language::Loaded;
use crate::domain::node_run::{ByteRange, NodeRun};

/// A comment, as `textobjects.scm` captures it.
pub const COMMENT: &str = "comment.outer";
/// A statement that does nothing yet, as `placeholders.scm` captures it.
pub const PLACEHOLDER: &str = "placeholder";
/// A string documenting the file, as `docstrings.scm` captures it.
pub const DOCSTRING: &str = "docstring";
/// A line that heads the file before its imports, as `preamble.scm` captures it: Go's
/// `package x`, Java's `package a.b;`, a C# file-scoped `namespace A;`.
pub const PREAMBLE: &str = "preamble";
/// A definition's parameter list, as `lists.scm` captures it.
pub const PARAMETERS: &str = "parameters";
/// A call's argument list, as `lists.scm` captures it.
pub const ARGUMENTS: &str = "arguments";
/// A call (or a struct literal), as `tags.scm` and `calls.scm` capture it.
pub const REFERENCE_CALL: &str = "reference.call";
/// A paragraph (or other run of prose), as `prose.scm` captures it.
pub const PROSE: &str = "prose";
/// A heading, as `prose.scm` captures it.
pub const HEADING: &str = "heading";
/// One item of a bracketed list, as `textobjects.scm` captures it.
pub const LIST_ITEM: &str = "parameter.inner";

/// A type (a struct or an enum), as `shapes.scm` captures it.
pub const SHAPE_TYPE: &str = "shape.type";
/// A type's name.
pub const SHAPE_NAME: &str = "shape.name";
/// A type's visibility, present only when one is written.
pub const SHAPE_PUBLIC: &str = "shape.public";
/// A type's generic parameters, present only when it declares some.
pub const SHAPE_GENERICS: &str = "shape.generics";
/// An enum's list of variants, even an empty one: what makes a type an enum.
pub const SHAPE_VARIANTS: &str = "shape.variants";
/// One variant of an enum.
pub const SHAPE_VARIANT: &str = "shape.variant";
/// A variant's name.
pub const SHAPE_VARIANT_NAME: &str = "shape.variant.name";
/// The fields a variant holds, present only when it holds some.
pub const SHAPE_VARIANT_DATA: &str = "shape.variant.data";
/// A part of the file that is not its top level: what is inside it is not read as a shape.
pub const SHAPE_NESTED: &str = "shape.nested";
/// One field of a type or a variant.
pub const FIELD: &str = "field";
/// A field's name; a field read by position has none.
pub const FIELD_NAME: &str = "field.name";
/// A field's visibility, present only when one is written.
pub const FIELD_PUBLIC: &str = "field.public";
/// A field's type, as written.
pub const FIELD_TYPE: &str = "field.type";
/// A function in an impl that implements no trait: a method of the type the impl is for.
pub const METHOD: &str = "method";
/// The name of the type a method's impl is for.
pub const METHOD_OF: &str = "method.of";
/// A method's name.
pub const METHOD_NAME: &str = "method.name";
/// A method's visibility, present only when one is written.
pub const METHOD_PUBLIC: &str = "method.public";
/// A method's receiver (the value it is called on), present only when it has one.
pub const METHOD_RECEIVER: &str = "method.receiver";
/// A method's generic parameters, present only when it declares some.
pub const METHOD_GENERICS: &str = "method.generics";
/// A method's return type, present only when one is written.
pub const METHOD_RETURNS: &str = "method.returns";
/// One parameter of a function, its receiver left out.
pub const PARAM: &str = "param";
/// A parameter's name.
pub const PARAM_NAME: &str = "param.name";
/// A parameter's type, as written.
pub const PARAM_TYPE: &str = "param.type";
/// An attribute, decorator or annotation (`#[cfg(test)]`, `@pytest.fixture`), as
/// `annotations.scm` captures it.
pub const ANNOTATION: &str = "annotation";
/// The item an annotation marks (the function, module or class after it), captured in the same
/// match as its `@annotation`.
pub const ANNOTATED: &str = "annotated";
/// A whole test, as a pack's or project's `tests.scm` captures it.
pub const TEST: &str = "test";
/// A test's name, in the same match as its `@test`.
pub const TEST_NAME: &str = "test.name";
/// What groups tests: a `describe` block, a test class, a module of tests.
pub const TEST_GROUP: &str = "test.group";
/// A group's name, in the same match as its `@test.group`.
pub const TEST_GROUP_NAME: &str = "test.group.name";
/// The path a file imports (`use crate::features::exercises::domain::exercise::ExerciseId`).
pub const IMPORT_PATH: &str = "import.path";

/// The captures that hold a whole definition, decorators, attributes, signature or doc comment
/// included.
pub const OUTER: [&str; 2] = ["function.outer", "class.outer"];
/// The captures that hold a definition's body.
const INNER: [&str; 2] = ["function.inner", "class.inner"];
/// One statement of a block.
const STATEMENT: &str = "statement.outer";

/// One match of one query: each capture's name and node, in the match's order.
pub type CapturedMatch<'t> = Vec<(String, Node<'t>)>;

/// An item an annotation marks, as a language's `annotations.scm` pairs them.
pub struct AnnotatedItem<'t> {
    /// The function, module, class or whole file the annotation marks.
    pub item: Node<'t>,
    /// The annotation's text exactly as written: `#[cfg(test)]`, `@pytest.fixture`.
    pub annotation: String,
}

/// A call the queries capture, and the name it calls.
///
/// Example: Dart's `repo.save(a, b)` is the run from `repo` to `(a, b)`, named `save`.
#[derive(Debug, Clone)]
pub struct Call<'t> {
    /// The call's nodes: the whole call in most languages; in a grammar with no call node, what
    /// is called and the argument part after it.
    pub run: NodeRun<'t>,
    /// The text of the match's `@name`: the function or method called, without its receiver.
    pub name: String,
}

/// Every match of every query file of a language over one file's tree.
pub struct Captures<'t> {
    matches: Vec<CapturedMatch<'t>>,
}

impl<'t> Captures<'t> {
    /// Runs each of the language's query files over the tree and keeps what they capture.
    pub fn of(lang: &Loaded, tree: &'t Tree, text: &str) -> Captures<'t> {
        let mut matches = Vec::new();
        for (_, query) in &lang.queries {
            let names = query.capture_names();
            let mut cursor = QueryCursor::new();
            let mut found = cursor.matches(query, tree.root_node(), text.as_bytes());
            while let Some(hit) = found.next() {
                matches.push(
                    hit.captures
                        .iter()
                        .map(|c| (names[c.index as usize].to_string(), c.node))
                        .collect(),
                );
            }
        }
        Captures { matches }
    }

    /// Every match, for a reader that needs the captures of one match together (a definition
    /// and its name).
    pub fn matches(&self) -> &[CapturedMatch<'t>] {
        &self.matches
    }

    /// The nodes captured under any of the names, in file order, each node once.
    ///
    /// Example: `nodes(&["comment.outer"])` gives a file's comments, first to last.
    pub fn nodes(&self, names: &[&str]) -> Vec<Node<'t>> {
        let mut found: Vec<Node<'t>> = self
            .matches
            .iter()
            .flatten()
            .filter(|(name, _)| names.contains(&name.as_str()))
            .map(|(_, node)| *node)
            .collect();
        in_file_order(&mut found);
        found
    }

    /// Whether the node itself is captured under the name.
    pub fn is(&self, name: &str, node: Node) -> bool {
        self.matches
            .iter()
            .flatten()
            .any(|(captured, other)| captured == name && other.id() == node.id())
    }

    /// The nodes captured under `capture`, each with the text of its match's `name_capture`,
    /// in file order; a node two patterns capture is kept once.
    ///
    /// Example: over a `tests.scm`, `named_by("test", "test.name", text)` gives each test with
    /// its name.
    pub fn named_by(
        &self,
        capture: &str,
        name_capture: &str,
        text: &str,
    ) -> Vec<(Node<'t>, String)> {
        let mut found: Vec<(Node<'t>, String)> = self
            .matches
            .iter()
            .filter_map(|captures| {
                let node = captures.iter().find(|(name, _)| name == capture)?.1;
                let name = captures.iter().find(|(name, _)| name == name_capture)?.1;
                Some((node, text[name.byte_range()].to_string()))
            })
            .collect();
        found.sort_by_key(|(node, _)| (node.start_byte(), node.id()));
        found.dedup_by_key(|(node, _)| node.id());
        found
    }

    /// Each call the queries capture (`@reference.call`), with the text of its `@name`, in file
    /// order. A call is the run its match captures: one node in most languages, or a head and
    /// the selectors after it where the grammar has no node for a call. Calls whose runs end at
    /// the same node are one call, and the longest run is kept: that is how two patterns, one
    /// matching `a.b(2)` and one only `.b(2)`, give one call.
    ///
    /// Example: over `f(g(x))`, the calls are `f(g(x))` named `f` and `g(x)` named `g`.
    pub fn calls(&self, text: &str) -> Vec<Call<'t>> {
        let found: Vec<Call<'t>> = self
            .matches
            .iter()
            .filter_map(|captures| call_in(captures, text))
            .collect();
        longest_per_last_node(found)
    }

    /// The `@arguments` list the call owns, anywhere inside it: the list inside the call that
    /// no smaller call inside it holds. Of several such lists (one inside an uncaptured call
    /// inside this one), the one no other holds; of several left, the first. A call with no
    /// list of its own (a macro, a block passed alone) has none. A shorter run ending at the
    /// call's own last node is the same call, not a smaller one.
    ///
    /// Examples: in `f(g(x))`, `(g(x))` is `f`'s and `(x)` is `g`'s. In `a.b(1).c(2)`, `(2)`
    /// is the outer call's and `(1)` the inner's. In Kotlin's `k(1) { g(3) }`, `(1)` is `k`'s
    /// although the call goes on after it, and `(3)` is `g`'s.
    pub fn arguments_of(&self, call: &Call<'t>) -> Option<Node<'t>> {
        let whole = call.run.bytes();
        let smaller_calls: Vec<NodeRun<'t>> = self
            .runs(&[REFERENCE_CALL])
            .into_iter()
            .filter(|other| {
                whole.contains(other.bytes())
                    && other.bytes() != whole
                    && other.last().id() != call.run.last().id()
            })
            .collect();
        let owned: Vec<Node<'t>> = self
            .nodes(&[ARGUMENTS])
            .into_iter()
            .filter(|list| call.run.holds(*list))
            .filter(|list| !smaller_calls.iter().any(|smaller| smaller.holds(*list)))
            .collect();
        owned
            .iter()
            .find(|list| {
                !owned
                    .iter()
                    .any(|other| other.id() != list.id() && holds(*other, **list))
            })
            .copied()
    }

    /// Each item an annotation marks: the `@annotated` and `@annotation` of one match, in file
    /// order. An item under several annotations is listed once for each.
    ///
    /// Example: over Rust's `annotations.scm`, `#[cfg(test)]\n#[allow(dead_code)]\nfn f() {}`
    /// gives `fn f() {}` marked by `#[cfg(test)]` and again marked by `#[allow(dead_code)]`.
    /// That query also pairs `#[cfg(test)]` with the attribute and comments between it and the
    /// function, which are part of what it marks.
    pub fn annotated(&self, text: &str) -> Vec<AnnotatedItem<'t>> {
        let mut found: Vec<AnnotatedItem<'t>> = self
            .matches
            .iter()
            .filter_map(|captures| {
                let item = captures.iter().find(|(name, _)| name == ANNOTATED)?.1;
                let annotation = captures.iter().find(|(name, _)| name == ANNOTATION)?.1;
                Some(AnnotatedItem {
                    item,
                    annotation: text[annotation.byte_range()].to_string(),
                })
            })
            .collect();
        found.sort_by_key(|marked| (marked.item.start_byte(), marked.item.id()));
        found
    }

    /// The nodes each match captures under each of the names, one run per match and name, in
    /// file order. A run two matches mark alike is kept once. See [`NodeRun`]: a name written on
    /// several nodes of one match marks the text from the first to the last.
    ///
    /// Example: over Haskell's `textobjects.scm`, `runs(&["function.outer"])` gives a signature
    /// with its equation as one run, and the equation alone as another.
    pub fn runs(&self, names: &[&str]) -> Vec<NodeRun<'t>> {
        let mut found: Vec<NodeRun<'t>> = self
            .matches
            .iter()
            .flat_map(|captures| names.iter().filter_map(|name| run_in(captures, name)))
            .collect();
        found.sort_by_key(|run| (run.bytes().start, std::cmp::Reverse(run.bytes().end)));
        found.dedup_by_key(|run| run.bytes());
        found
    }

    /// The items of a definition's body, in order, comments left out: what `textobjects.scm`
    /// captures as its `@function.inner` or `@class.inner`, and, when that capture is a block
    /// whose children are `@statement.outer`s, those statements.
    ///
    /// Example: for `def f():\n    x = 1\n    # done\n` the items are `x = 1`; for Rust's
    /// `fn f() { todo!() }`, the `todo!()`. A body with nothing in it (`fn f() {}`) has none.
    pub fn body_items(&self, definition: &NodeRun<'t>) -> Vec<Node<'t>> {
        self.body_of(definition)
            .into_iter()
            .flat_map(|inner| self.statements_of(inner).unwrap_or_else(|| vec![inner]))
            .filter(|item| item.is_named() && !self.is(COMMENT, *item))
            .collect()
    }

    /// What `textobjects.scm` captures as the definition's own body, comments included: the
    /// `@function.inner`/`@class.inner` captures inside it that no smaller definition holds.
    pub fn body_of(&self, definition: &NodeRun<'t>) -> Vec<Node<'t>> {
        let outers = self.nodes(&OUTER);
        self.nodes(&INNER)
            .into_iter()
            .filter(|inner| inner.is_named())
            .filter(|inner| is_own(definition, *inner, &outers))
            .collect()
    }

    /// The capture under `name` that belongs to the definition itself (a nested definition's
    /// does not): its parameter list, say.
    pub fn own(&self, name: &str, definition: &NodeRun<'t>) -> Option<Node<'t>> {
        let outers = self.nodes(&OUTER);
        self.nodes(&[name])
            .into_iter()
            .find(|node| is_own(definition, *node, &outers))
    }

    /// The items of a bracketed list, in order, comments left out: the `@parameter.inner`
    /// captures whose parent is the list.
    pub fn list_items(&self, list: Node<'t>) -> Vec<Node<'t>> {
        self.nodes(&[LIST_ITEM])
            .into_iter()
            .filter(|item| item.parent().is_some_and(|parent| parent.id() == list.id()))
            .filter(|item| !self.is(COMMENT, *item))
            .collect()
    }

    /// A block's statements, when its children are captured as `@statement.outer`.
    fn statements_of(&self, block: Node<'t>) -> Option<Vec<Node<'t>>> {
        let mut cursor = block.walk();
        let children: Vec<Node<'t>> = block.named_children(&mut cursor).collect();
        let statements: Vec<Node<'t>> = children
            .into_iter()
            .filter(|child| self.is(STATEMENT, *child))
            .collect();
        (!statements.is_empty()).then_some(statements)
    }
}

/// Whether the node is inside the definition and no smaller whole definition (an
/// `@function.outer`/`@class.outer` strictly inside it) holds it. An outer that is one of the
/// definition's own nodes is not a smaller definition: when a unit is a signature and a body
/// side by side, the body may be captured as an outer too, and what is in it is still the
/// unit's own.
fn is_own(definition: &NodeRun, node: Node, outers: &[Node]) -> bool {
    let whole = definition.bytes();
    let bytes = ByteRange::of(&node);
    let strictly_holds = |outer: ByteRange| outer.contains(bytes) && outer != bytes;
    strictly_holds(whole)
        && !outers.iter().any(|outer| {
            let outer_bytes = ByteRange::of(outer);
            strictly_holds(outer_bytes)
                && whole.contains(outer_bytes)
                && outer_bytes != whole
                && !definition.has_node(*outer)
        })
}

fn holds(outer: Node, inner: Node) -> bool {
    ByteRange::of(&outer).contains(ByteRange::of(&inner))
}

/// The run of the nodes one match captures under the name; `None` when it captures none.
fn run_in<'t>(captures: &CapturedMatch<'t>, name: &str) -> Option<NodeRun<'t>> {
    NodeRun::of(
        captures
            .iter()
            .filter(|(captured, _)| captured == name)
            .map(|(_, node)| *node)
            .collect(),
    )
}

/// The call one match captures: its `@reference.call` run and the text of its `@name`; `None`
/// when the match has either missing.
fn call_in<'t>(captures: &CapturedMatch<'t>, text: &str) -> Option<Call<'t>> {
    let run = run_in(captures, REFERENCE_CALL)?;
    let name = captures.iter().find(|(name, _)| name == "name")?.1;
    Some(Call {
        run,
        name: text[name.byte_range()].to_string(),
    })
}

/// One call for each last node, the one whose run starts first, in file order (an outer call
/// before a call inside it that starts where it does).
fn longest_per_last_node(mut calls: Vec<Call>) -> Vec<Call> {
    calls.sort_by_key(|call| (call.run.last().id(), call.run.bytes().start));
    calls.dedup_by_key(|call| call.run.last().id());
    calls.sort_by_key(|call| {
        (
            call.run.bytes().start,
            std::cmp::Reverse(call.run.bytes().end),
        )
    });
    calls
}

fn in_file_order(nodes: &mut Vec<Node>) {
    nodes.sort_by_key(|node| {
        (
            node.start_byte(),
            std::cmp::Reverse(node.end_byte()),
            node.id(),
        )
    });
    nodes.dedup_by_key(|node| node.id());
}
