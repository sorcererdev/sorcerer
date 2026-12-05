//! Anchor phrases resolved with the language's own query captures (see
//! `sorcerer_core::domain::captures`): `imports.scm`'s `@import.path` for the imports, the
//! `@definition.*` and `@reference.call` captures for definitions and calls by name,
//! `textobjects.scm`'s `@function.inner`/`@class.inner`, `@parameter.inner` and `@comment.outer`
//! for bodies, list items and comments, and `lists.scm`'s `@parameters`/`@arguments` for the lists.
//! A language gets anchors by having those captures; nothing here names a language or a node kind.

use std::path::Path;

use sorcerer_core::Result;
use sorcerer_core::domain::captures::{COMMENT, Call, Captures, DOCSTRING, PARAMETERS, PREAMBLE};
use sorcerer_core::domain::language::Loaded;
use sorcerer_core::domain::node_run::NodeRun;
use sorcerer_core::domain::unit::{WholeDefinition, definitions_of};
use tree_sitter::{Node, Tree};

use crate::domain::anchor::{
    Anchor, Place, Position, Resolution, Target, indent_of, resolve_in_text,
};
use crate::domain::language_syntax::list_separator;
use crate::ports::anchors::Anchors;
use crate::ports::grammars::Grammars;

/// The anchors over a set of grammars: the wiring's own, or a borrowed one in a test.
pub struct QueryAnchors<G> {
    grammars: G,
}

impl<G: Grammars> QueryAnchors<G> {
    pub fn new(grammars: G) -> QueryAnchors<G> {
        QueryAnchors { grammars }
    }
}

impl<G: Grammars> Anchors for QueryAnchors<G> {
    fn resolve(&self, file: &Path, text: &str, anchor: &Anchor) -> Result<Resolution> {
        self.resolve_with(file, text, anchor, None)
    }

    fn resolve_inserting(
        &self,
        file: &Path,
        text: &str,
        anchor: &Anchor,
        inserting: &str,
    ) -> Result<Resolution> {
        self.resolve_with(file, text, anchor, Some(inserting))
    }
}

impl<G: Grammars> QueryAnchors<G> {
    /// Where the phrase points, choosing by the text to insert when there is one.
    fn resolve_with(
        &self,
        file: &Path,
        text: &str,
        anchor: &Anchor,
        inserting: Option<&str>,
    ) -> Result<Resolution> {
        if let Some(found) = resolve_in_text(anchor, text) {
            return Ok(found);
        }
        let Some(loaded) = self.grammars.for_path(file)? else {
            return Ok(refused(
                "no language covers the file, so only `marker`, `line matching` and `file` work in it",
            ));
        };
        let Some(tree) = loaded.parse(text)? else {
            return Ok(refused("the file cannot be parsed"));
        };
        let parsed = Parsed {
            loaded: &loaded,
            tree: &tree,
            text,
            captures: Captures::of(&loaded, &tree, text),
        };
        Ok(match &anchor.target {
            Target::Imports => parsed.imports(anchor.position, inserting),
            Target::Function(name) => {
                parsed.in_definition(Definition::Function, name, anchor.position)
            }
            Target::Class(name) => parsed.in_definition(Definition::Class, name, anchor.position),
            Target::ParametersIn(name) => parsed.parameters(name, anchor.position),
            Target::Call { name, within } => parsed.call(name, within.as_deref(), anchor.position),
            _ => refused("this target needs no grammar"),
        })
    }
}

fn refused(why: &str) -> Resolution {
    Resolution::Refused { why: why.into() }
}

/// What the queries tag a definition as: `@definition.function` or `@definition.method` is a
/// function, `@definition.class` a class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Definition {
    Function,
    Class,
}

impl Definition {
    fn word(self) -> &'static str {
        match self {
            Definition::Function => "function",
            Definition::Class => "class",
        }
    }

    /// The definition a capture names, or `None` for one that only holds others (a module, an
    /// impl).
    fn of_capture(capture: &str) -> Option<Definition> {
        match capture.strip_prefix("definition.")? {
            "function" | "method" => Some(Definition::Function),
            "class" => Some(Definition::Class),
            _ => None,
        }
    }
}

/// One definition the queries tag, as core's `definitions_of` reads it: what it is (if a phrase
/// can name it), its own nodes, its whole (with the decorators, signature or doc comment the
/// language joins to it), its bare name.
#[derive(Clone)]
struct Tagged<'a> {
    kind: Option<Definition>,
    definition: NodeRun<'a>,
    whole: WholeDefinition,
    name: String,
}

impl Tagged<'_> {
    /// Whether the other definition lies inside this one's own nodes (and is not this one).
    fn holds(&self, other: &Tagged) -> bool {
        let (own, inner) = (self.definition.bytes(), other.definition.bytes());
        own != inner && own.contains(inner)
    }
}

/// A file parsed in its language, with what its queries capture.
struct Parsed<'a> {
    loaded: &'a Loaded,
    tree: &'a Tree,
    text: &'a str,
    captures: Captures<'a>,
}

impl<'a> Parsed<'a> {
    /// `end of imports`: after the last top-level import, or, given the text to insert, where
    /// it keeps the last block of imports in order; `start of`: before the first. A file with
    /// none takes them after its leading comments and docstring.
    fn imports(&self, position: Position, inserting: Option<&str>) -> Resolution {
        let imports = self.top_level_imports();
        let row = match (imports.first(), imports.last(), position) {
            (Some(first), _, Position::Start | Position::Before) => first.start_position().row,
            (_, Some(last), _) => inserting
                .and_then(|text| self.row_in_order(&imports, text))
                .unwrap_or_else(|| row_after(*last)),
            _ => self.row_after_the_preamble(),
        };
        lines_at(row, String::new(), String::new())
    }

    /// The row that keeps the last block of imports (the run with no other line between them)
    /// in order with `inserting` among them: the row of the first import that sorts after it.
    /// `None` when the block is not in order by its text, or nothing in it sorts after
    /// `inserting` (it then goes at the end, as without it). Order is the text's, whitespace
    /// collapsed: the order a sorted list of imports already has in any language.
    ///
    /// Example: the block `from a import x` / `from c import y` and `from b import z` give the
    /// row of `from c import y`.
    fn row_in_order(&self, imports: &[Node<'a>], inserting: &str) -> Option<usize> {
        let block = last_block(imports);
        let texts: Vec<String> = block
            .iter()
            .map(|import| collapsed(&self.text[import.byte_range()]))
            .collect();
        if !texts.is_sorted() {
            return None;
        }
        let inserting = collapsed(inserting);
        block
            .iter()
            .zip(&texts)
            .find(|(_, text)| **text > inserting)
            .map(|(import, _)| import.start_position().row)
    }

    /// The top-level statements holding an `@import.path`, in file order. A whole definition
    /// (a function, a class, a module block) holds its imports inside, so it is not one.
    fn top_level_imports(&self) -> Vec<Node<'a>> {
        let mut statements: Vec<Node<'a>> = self
            .captures
            .nodes(&["import.path"])
            .into_iter()
            .filter_map(|capture| self.top_level_ancestor(capture))
            .filter(|statement| !self.is_a_whole_definition(*statement))
            .collect();
        statements.sort_by_key(Node::start_byte);
        statements.dedup_by_key(|statement| statement.id());
        statements
    }

    fn is_a_whole_definition(&self, node: Node<'a>) -> bool {
        self.captures.is("function.outer", node) || self.captures.is("class.outer", node)
    }

    /// The row after the file's leading comments, its docstring and its package or namespace
    /// line (`@comment.outer`, `@docstring`, `@preamble`), or 0.
    fn row_after_the_preamble(&self) -> usize {
        let root = self.tree.root_node();
        let mut cursor = root.walk();
        root.named_children(&mut cursor)
            .take_while(|node| {
                [COMMENT, DOCSTRING, PREAMBLE]
                    .iter()
                    .any(|capture| self.captures.is(capture, *node))
            })
            .last()
            .map_or(0, row_after)
    }

    /// Inside a function's or class's body (`start of`/`end of`, indented like its statements),
    /// or around the whole definition (`before`/`after`, indented like it): `before` is above
    /// the decorators, attributes, signature or doc comment the language joins to it, so nothing
    /// lands between a decorator and its function.
    fn in_definition(&self, kind: Definition, name: &str, position: Position) -> Resolution {
        let tagged = match self.the_one(kind, name) {
            Ok(tagged) => tagged,
            Err(miss) => return miss,
        };
        let indent_at = |row: usize| indent_of(self.line(row));
        let first_row = tagged.whole.lines().start as usize - 1;
        match position {
            Position::Before => lines_at(first_row, indent_at(first_row), String::new()),
            // the whole ends where the definition ends; its last line, from 1, is the row after
            Position::After => lines_at(
                tagged.whole.lines().end as usize,
                indent_at(first_row),
                String::new(),
            ),
            Position::Start | Position::End => {
                let items = self.captures.body_items(&tagged.definition);
                let item = if position == Position::Start {
                    items.first()
                } else {
                    items.last()
                };
                match item {
                    None => refused(&format!("{} `{name}` has an empty body", kind.word())),
                    Some(item) if position == Position::Start => {
                        let row = item.start_position().row;
                        lines_at(row, indent_at(row), String::new())
                    }
                    Some(item) => lines_at(
                        row_after(*item),
                        indent_at(item.start_position().row),
                        String::new(),
                    ),
                }
            }
        }
    }

    /// Inside the function's parameter list (its own `@parameters`).
    fn parameters(&self, name: &str, position: Position) -> Resolution {
        let function = match self.the_one(Definition::Function, name) {
            Ok(function) => function,
            Err(miss) => return miss,
        };
        match self.captures.own(PARAMETERS, &function.definition) {
            Some(list) => self.in_list(list, position),
            None => refused(&format!("function `{name}` has no parameter list")),
        }
    }

    /// Inside the argument list of the one call named `name` (inside `within` when given).
    fn call(&self, name: &str, within: Option<&str>, position: Position) -> Resolution {
        let around = match within {
            None => None,
            Some(function) => match self.the_one(Definition::Function, function) {
                Ok(found) => Some(found.definition.bytes()),
                Err(miss) => return miss,
            },
        };
        let calls: Vec<Call<'a>> = self
            .captures
            .calls(self.text)
            .into_iter()
            .filter(|call| call.name == name || self.callee_text(call) == squeezed(name))
            .filter(|call| around.is_none_or(|function| function.contains(call.run.bytes())))
            .collect();
        let what = format!("call `{name}`");
        match calls.as_slice() {
            [] => Resolution::Missing { what },
            [call] => match self.captures.arguments_of(call) {
                Some(list) => self.in_list(list, position),
                None => refused(&format!("{what} has no argument list")),
            },
            _ => Resolution::Several {
                what,
                count: calls.len(),
            },
        }
    }

    /// A place inside a bracketed list: on its line when the list is written on one line, else on
    /// a line of its own like the items, with the list's separator.
    fn in_list(&self, list: Node<'a>, position: Position) -> Resolution {
        if matches!(position, Position::Before | Position::After) {
            return refused("a list's place is `start of` or `end of`");
        }
        let items = self.captures.list_items(list);
        let Some(separator) = self.separator_of(&items) else {
            return refused(&format!(
                "a list of one item or none takes the separator `[syntax] list_separator` names, and the language {} names none",
                self.loaded.language.name
            ));
        };
        let (Some(first), Some(last)) = (items.first(), items.last()) else {
            return Resolution::At(self.inside_an_empty_list(list));
        };
        let one_line = list.start_position().row == list.end_position().row;
        let item_indent = |item: &Node| indent_of(self.line(item.start_position().row));
        match (position, one_line) {
            (Position::Start, true) => {
                in_line_at(*first, true, String::new(), format!("{separator} "))
            }
            (Position::End, true) => {
                in_line_at(*last, false, format!("{separator} "), String::new())
            }
            (Position::Start, false) => {
                lines_at(first.start_position().row, item_indent(first), separator)
            }
            _ => {
                let after_last = self.text[last.end_byte()..].trim_start();
                if after_last.starts_with(&separator) {
                    lines_at(row_after(*last), item_indent(last), separator)
                } else {
                    let prefix = format!("{separator}\n{}", item_indent(last));
                    in_line_at(*last, false, prefix, String::new())
                }
            }
        }
    }

    /// Right after the list's opening token (its first child), on its line.
    fn inside_an_empty_list(&self, list: Node<'a>) -> Place {
        let at = list
            .child(0)
            .map_or(list.start_position(), |open| open.end_position());
        Place::InLine {
            row: at.row,
            column: at.column,
            prefix: String::new(),
            suffix: String::new(),
        }
    }

    /// The text between the list's last two items, trimmed; for a list of one or none, the
    /// language's `[syntax] list_separator`.
    fn separator_of(&self, items: &[Node<'a>]) -> Option<String> {
        let between = match items {
            [.., before, last] => self.text[before.end_byte()..last.start_byte()].trim(),
            _ => "",
        };
        if between.is_empty() {
            list_separator(&self.loaded.language)
        } else {
            Some(between.into())
        }
    }

    /// The one definition of this kind by this name; a `Class.method` name (with the language's
    /// `unit_separator`) is a method inside that class. None, or several, is the miss to say.
    fn the_one(&self, kind: Definition, name: &str) -> std::result::Result<Tagged<'a>, Resolution> {
        let separator = self.loaded.language.unit_separator.as_str();
        let words: Vec<&str> = if separator.is_empty() {
            vec![name]
        } else {
            name.split(separator).collect()
        };
        let what = format!("{} `{name}`", kind.word());
        let Some((own, outer)) = words.split_last() else {
            return Err(Resolution::Missing { what });
        };
        let all = self.definitions();
        let found: Vec<&Tagged<'a>> = all
            .iter()
            .filter(|tagged| {
                tagged.kind == Some(kind)
                    && tagged.name == *own
                    && outer.iter().all(|word| {
                        all.iter()
                            .any(|around| around.name == *word && around.holds(tagged))
                    })
            })
            .collect();
        match found.as_slice() {
            [] => Err(Resolution::Missing { what }),
            [one] => Ok((*one).clone()),
            _ => Err(Resolution::Several {
                what,
                count: found.len(),
            }),
        }
    }

    /// Every definition the queries tag, as core reads units (`definitions_of`: a definition
    /// written on several nodes is one, widened over what the language joins to it).
    fn definitions(&self) -> Vec<Tagged<'a>> {
        definitions_of(&self.captures, self.text)
            .into_iter()
            .map(|found| Tagged {
                kind: Definition::of_capture(&found.capture),
                definition: found.definition,
                whole: found.whole,
                name: found.name,
            })
            .collect()
    }

    /// The ancestor of the node (or the node) that sits directly in the file.
    fn top_level_ancestor(&self, node: Node<'a>) -> Option<Node<'a>> {
        let root = self.tree.root_node();
        std::iter::successors(Some(node), Node::parent).find(|candidate| {
            candidate
                .parent()
                .is_some_and(|parent| parent.id() == root.id())
        })
    }

    /// A call's text up to its arguments, its comments and its spaces and line breaks left out,
    /// so a chain written over several lines is found as it reads on one: `repo.save` in
    /// `repo.save(x)` and in `repo\n    // keep\n    .save(x)`.
    fn callee_text(&self, call: &Call<'a>) -> String {
        let bytes = call.run.bytes();
        let end = self
            .captures
            .arguments_of(call)
            .map_or(bytes.end, |arguments| arguments.start_byte());
        let comments: Vec<Node<'a>> = self
            .captures
            .nodes(&[COMMENT])
            .into_iter()
            .filter(|comment| comment.start_byte() >= bytes.start && comment.end_byte() <= end)
            .collect();
        let (mut callee, at) =
            comments
                .iter()
                .fold((String::new(), bytes.start), |(callee, at), comment| {
                    if comment.start_byte() < at {
                        return (callee, at);
                    }
                    (
                        callee + &self.text[at..comment.start_byte()],
                        comment.end_byte(),
                    )
                });
        callee.push_str(&self.text[at..end]);
        squeezed(&callee)
    }

    fn line(&self, row: usize) -> &'a str {
        self.text.lines().nth(row).unwrap_or("")
    }
}

/// The text with every space and line break taken out.
fn squeezed(text: &str) -> String {
    text.split_whitespace().collect()
}

/// The row after a node's last line. A node that ends at the start of a line (a comment that
/// holds its line ending) ends on the line before.
fn row_after(node: Node) -> usize {
    let (start, end) = (node.start_position(), node.end_position());
    if end.column == 0 && end.row > start.row {
        end.row
    } else {
        end.row + 1
    }
}

/// The imports at the end of the list that follow one another with no other line between them.
fn last_block<'n, 'a>(imports: &'n [Node<'a>]) -> &'n [Node<'a>] {
    let starts_the_block = imports
        .windows(2)
        .rposition(|pair| row_after(pair[0]) != pair[1].start_position().row)
        .map_or(0, |gap| gap + 1);
    &imports[starts_the_block..]
}

/// The text with each run of whitespace as one space.
fn collapsed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn lines_at(row: usize, indent: String, suffix: String) -> Resolution {
    Resolution::At(Place::Lines {
        row,
        indent,
        suffix,
    })
}

/// On the item's line, before it (`before_item`) or after it.
fn in_line_at(item: Node, before_item: bool, prefix: String, suffix: String) -> Resolution {
    let at = if before_item {
        item.start_position()
    } else {
        item.end_position()
    };
    Resolution::At(Place::InLine {
        row: at.row,
        column: at.column,
        prefix,
        suffix,
    })
}
