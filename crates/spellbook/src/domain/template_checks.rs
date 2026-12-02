//! A template body checked when its generator loads, so a mistake in a loop, a part or a lookup
//! is a load error naming the template line rather than a surprise when someone generates.

use std::collections::BTreeMap;

use sorcerer_core::domain::template_blocks::{
    Loop, Node, Path, Scope, Step, holes_in_loops, loops_in, walk_paths,
};

use crate::domain::generator::{Generator, InputKind};
use crate::domain::generator_problems::function_style_text;
use crate::domain::inputs::ITEM;
use crate::domain::layout_schema::LAYOUT;
use crate::domain::list_items::ItemPattern;
use crate::domain::model_schema::{Part, ROOT, Schema};
use crate::domain::tables::Rows;

/// What a body may name: the generator (its inputs, list patterns and tables), the names a
/// template may use (inputs, the built-ins and derived names), and the input an `each` edit
/// that writes this template walks (its `item` is one of that input's items).
pub struct BodyNames<'g> {
    pub generator: &'g Generator,
    pub known: &'g [&'g str],
    pub each: Option<&'g str>,
}

/// Checks a body's tree: each loop walks a list input, or a list in a root input's model, under
/// a name of its own, and keeps `distinct` only a text part of its items; no hole sits inside a
/// loop; and every path names something the generator gives: an item's part, `loop`'s `first`,
/// `last` or `index`, a name, a table's column looked up by a part `keys_of` checks, or a part of
/// a root input's model (see `model_schema`), an item of a model list picked by its name
/// (`tables.tables[t.parent]`) among them.
///
/// Example: in a loop `{= for f in fields =}` over items `{name}:{kind}`, `{= f.colour =}` on
/// line 2 is refused with "`f.colour` (line 2): an item of `fields` has the parts name, kind,
/// optional"; in `{= for t in root.types =}`, `{= t.colour =}` with "a type of `root` has
/// depth, fields, …".
pub fn check_body(nodes: &[Node<'_>], names: &BodyNames) -> Result<(), String> {
    loop_items_have_names_of_their_own(nodes, names)?;
    loops_walk_lists(nodes, names)?;
    no_hole_inside_a_loop(nodes)?;
    paths_name_what_the_generator_gives(nodes, names)
}

fn loop_items_have_names_of_their_own(nodes: &[Node<'_>], names: &BodyNames) -> Result<(), String> {
    match loops_in(nodes)
        .into_iter()
        .find_map(|found| Some((found.item, found.list, names.taken_name(found.item)?)))
    {
        Some((item, list, what)) => Err(format!(
            "{}: `{item}` is {what}; name the item something else",
            loop_tag(item, list)
        )),
        None => Ok(()),
    }
}

/// Each loop's list, met where the loop sits (so the loops around it are known), is a list
/// input or ends on a list of a root input's model; a `distinct` part is a text part of its
/// items.
fn loops_walk_lists(nodes: &[Node<'_>], names: &BodyNames) -> Result<(), String> {
    let loops = loops_in(nodes);
    let mut first_problem = None;
    walk_paths(nodes, &mut |path, scope| {
        let walked_by = loops.iter().find(|found| std::ptr::eq(found.list, path));
        if let (None, Some(found)) = (&first_problem, walked_by) {
            first_problem = loop_list_problem(found.item, path, &scope, names)
                .or_else(|| distinct_part_problem(found, &scope, names));
        }
    });
    first_problem.map_or(Ok(()), Err)
}

/// Why a loop's list is not one, or nothing when it is.
fn loop_list_problem(
    item: &str,
    list: &Path<'_>,
    scope: &Scope<'_, '_>,
    names: &BodyNames,
) -> Option<String> {
    let tag = loop_tag(item, list);
    if names.picks_list(list).is_some() {
        return None;
    }
    if let Some(model) = model_record(list.root, scope, names) {
        return match model_end(list, &model) {
            Ok(ModelEnd::List(_)) => None,
            Ok(_) => Some(format!("{tag}: `{list}` is not a list")),
            Err(why) => Some(why),
        };
    }
    match names.list_pattern(&list.to_string()) {
        Some(_) => None,
        None => Some(format!("{tag}: `{list}` is not a list input")),
    }
}

/// Why a loop's `distinct` part is not a text part of its list's items, or nothing when it is
/// (or the loop has none).
///
/// Example: `{= for t in root.types distinct fields =}` is refused with "`fields` is a list,
/// not text: a type of `root` has the text parts depth, form, name, parent, parent_field".
fn distinct_part_problem(
    found: &Loop<'_, '_>,
    scope: &Scope<'_, '_>,
    names: &BodyNames,
) -> Option<String> {
    let part = found.distinct?;
    let (owner, text_parts) = item_text_parts(found.list, scope, names)?;
    match text_parts.iter().any(|known| known == part) {
        true => None,
        false => Some(distinct_part_text(found, part, &owner, &text_parts)),
    }
}

/// What a sentence calls an item of the loop's list, and the parts of it that are text.
fn item_text_parts(
    list: &Path<'_>,
    scope: &Scope<'_, '_>,
    names: &BodyNames,
) -> Option<(String, Vec<String>)> {
    let record = names.picks_list(list).or_else(|| {
        let model = model_record(list.root, scope, names)?;
        match model_end(list, &model) {
            Ok(ModelEnd::List(schema)) => Some(ModelRecord {
                input: model.input,
                schema,
            }),
            _ => None,
        }
    });
    if let Some(record) = record {
        return Some((
            record.schema.called_in(&record.input),
            record
                .schema
                .text_part_names()
                .into_iter()
                .map(str::to_string)
                .collect(),
        ));
    }
    let pattern = names.list_pattern(&list.to_string())?;
    let text_parts = pattern
        .text_parts()
        .into_iter()
        .map(str::to_string)
        .collect();
    Some((format!("an item of `{list}`"), text_parts))
}

/// "`{= for t in root.types distinct fields =}` (line 1): `distinct fields`: a type of `root`
/// has the text parts depth, form, name, parent, parent_field".
fn distinct_part_text(
    found: &Loop<'_, '_>,
    part: &str,
    owner: &str,
    text_parts: &[String],
) -> String {
    format!(
        "`{{= for {} in {} distinct {part} =}}` (line {}): `distinct` keeps one item for each \
         value of a text part, and {owner} has the text parts {}",
        found.item,
        found.list,
        found.list.line,
        text_parts.join(", ")
    )
}

/// `{= for f in fields =}` (line 3).
fn loop_tag(item: &str, list: &Path<'_>) -> String {
    format!("`{{= for {item} in {list} =}}` (line {})", list.line)
}

fn no_hole_inside_a_loop(nodes: &[Node<'_>]) -> Result<(), String> {
    match holes_in_loops(nodes).first() {
        Some((name, line)) => Err(format!(
            "a hole inside `{{= for =}}` would repeat; move `{{= ? {name} … =}}` (line {line}) outside the loop"
        )),
        None => Ok(()),
    }
}

fn paths_name_what_the_generator_gives(
    nodes: &[Node<'_>],
    names: &BodyNames,
) -> Result<(), String> {
    let written = written_paths(nodes);
    let mut first_problem = None;
    walk_paths(nodes, &mut |path, scope| {
        let used = match written.iter().any(|value| std::ptr::eq(*value, path)) {
            true => PathUse::Written,
            false => PathUse::Read,
        };
        if first_problem.is_none() {
            first_problem = check_path(path, used, &scope, names).err();
        }
    });
    first_problem.map_or(Ok(()), Err)
}

/// Whether a path's value is written into the text (`{= t.name =}`) or only read: tested by a
/// condition, walked by a loop, or a lookup's key.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PathUse {
    Written,
    Read,
}

/// The path of every value node, inside loops and branches too.
fn written_paths<'a, 't>(nodes: &'a [Node<'t>]) -> Vec<&'a Path<'t>> {
    nodes
        .iter()
        .flat_map(|node| match node {
            Node::Value { path, .. } => vec![path],
            Node::For { body, .. } => written_paths(body),
            Node::If {
                branches,
                otherwise,
                ..
            } => branches
                .iter()
                .flat_map(|(_, body)| written_paths(body))
                .chain(written_paths(otherwise))
                .collect(),
            Node::Text(_) | Node::Hole { .. } => Vec::new(),
        })
        .collect()
}

/// What a path's root is decides what may follow it.
fn check_path(
    path: &Path<'_>,
    used: PathUse,
    scope: &Scope<'_, '_>,
    names: &BodyNames,
) -> Result<(), String> {
    if let Some(list) = names.each_list_input(path.root) {
        return item_path(path, list, names);
    }
    if let Some(model) = model_record(path.root, scope, names) {
        return model_path(path, used, &model);
    }
    if let Some(list) = list_walked_by(scope, path.root) {
        return item_path(path, &list.to_string(), names);
    }
    if path.root == LOOP && !scope.loops.is_empty() {
        return loop_path(path);
    }
    if names.known.contains(&path.root) {
        return plain_name_path(path, names);
    }
    if let Some(rows) = names.generator.tables.rows(path.root) {
        return table_path(path, rows, scope, names);
    }
    Err(unknown_name_text(path, names.known))
}

/// A name the generator does not give: olifant's function style gets the filter to write,
/// anything else the list of names.
///
/// Example: "`nope` is not an input or a derived name, on line 3 (they are: command, timestamp)".
fn unknown_name_text(path: &Path<'_>, known: &[&str]) -> String {
    function_style_text(path.root).unwrap_or_else(|| {
        format!(
            "`{}` is not an input or a derived name, on line {} (they are: {})",
            path.root,
            path.line,
            known.join(", ")
        )
    })
}

/// The record a loop binds beside its item.
const LOOP: &str = "loop";
const LOOP_PARTS: &[&str] = &["first", "last", "index"];

/// The list the innermost loop with this item name walks.
fn list_walked_by<'a, 't>(scope: &Scope<'a, 't>, item: &str) -> Option<&'a Path<'t>> {
    scope
        .loops
        .iter()
        .rev()
        .find(|(name, _)| *name == item)
        .map(|(_, list)| *list)
}

/// A record of a root input's model a path's root names: the model itself, or the item of a
/// loop over one of its lists; with the root input it comes from, for the sentences.
struct ModelRecord {
    input: String,
    schema: &'static Schema,
}

/// Where a path into a model ends.
enum ModelEnd {
    Record(&'static Schema),
    Value,
    /// Text that is a key of the kinds table (see [`Part::KindKey`]).
    KindKey,
    Flag,
    List(&'static Schema),
}

/// The model record a path's root names: a root input (its model), a tables input (its
/// tables, see `layout_schema`), the `item` of an `each` over a picks input, or a loop item whose
/// list (read with the loops outside that loop) is a picks input or ends on a list of one.
///
/// Example: inside `{= for t in root.types =}`, `t` is a type of `root`; inside
/// `{= for c in t.columns =}` over `tables.tables`, `c` is a column of `tables`.
fn model_record(root: &str, scope: &Scope<'_, '_>, names: &BodyNames) -> Option<ModelRecord> {
    if let Some(schema) = names.record_schema_of(root) {
        return Some(ModelRecord {
            input: root.to_string(),
            schema,
        });
    }
    if let Some(record) = names.each_item_record(root) {
        return Some(record);
    }
    let at = scope.loops.iter().rposition(|(item, _)| *item == root)?;
    let list = scope.loops[at].1;
    if let Some(record) = names.picks_list(list) {
        return Some(record);
    }
    let outside = Scope {
        loops: scope.loops[..at].to_vec(),
    };
    let around = model_record(list.root, &outside, names)?;
    match model_end(list, &around) {
        Ok(ModelEnd::List(schema)) => Some(ModelRecord {
            input: around.input,
            schema,
        }),
        _ => None,
    }
}

/// `t.name`: each step a part of the record before it; a value ends the path. A record alone
/// is refused, since it is not text; so is a list or a flag written into the text (a condition
/// may test either).
///
/// Example: `{= root.types =}` is refused with "walk it with `{= for … in root.types =}`", and
/// `{= if root.types =}` is fine.
fn model_path(path: &Path<'_>, used: PathUse, model: &ModelRecord) -> Result<(), String> {
    match (model_end(path, model)?, used) {
        (ModelEnd::Record(schema), _) => Err(bare_record_text(path, model, schema)),
        (ModelEnd::List(_), PathUse::Written) => Err(list_written_text(path)),
        (ModelEnd::Flag, PathUse::Written) => Err(flag_written_text(path)),
        (ModelEnd::Value | ModelEnd::KindKey, _)
        | (ModelEnd::List(_) | ModelEnd::Flag, PathUse::Read) => Ok(()),
    }
}

/// "`{= root.types =}` (line 1): `root.types` is a list; walk it with `{= for … in root.types =}`".
fn list_written_text(path: &Path<'_>) -> String {
    format!(
        "`{{= {path} =}}` (line {}): `{path}` is a list; walk it with `{{= for … in {path} =}}`",
        path.line
    )
}

/// "`{= t.many =}` (line 1): `t.many` is a flag; test it with `{= if t.many =}`".
fn flag_written_text(path: &Path<'_>) -> String {
    format!(
        "`{{= {path} =}}` (line {}): `{path}` is a flag; test it with `{{= if {path} =}}`",
        path.line
    )
}

/// Walks a path's steps through the model's records.
fn model_end(path: &Path<'_>, model: &ModelRecord) -> Result<ModelEnd, String> {
    path.steps.iter().enumerate().try_fold(
        ModelEnd::Record(model.schema),
        |end, (at, step)| match (end, step) {
            (ModelEnd::Record(schema), Step::Field(part)) => match schema.part(part) {
                Some(Part::Value) => Ok(ModelEnd::Value),
                Some(Part::KindKey) => Ok(ModelEnd::KindKey),
                Some(Part::Flag) => Ok(ModelEnd::Flag),
                Some(Part::List(inner)) => Ok(ModelEnd::List(inner)),
                Some(Part::Record(inner)) => Ok(ModelEnd::Record(inner)),
                None => Err(no_such_part_text(path, model, schema)),
            },
            (ModelEnd::Record(schema), Step::Key(_)) => Err(no_such_part_text(path, model, schema)),
            (ModelEnd::Value | ModelEnd::KindKey, _) => Err(format!(
                "`{path}` (line {}): `{}` is text, it has no parts",
                path.line,
                path.written_upto(at)
            )),
            (ModelEnd::Flag, _) => Err(format!(
                "`{path}` (line {}): `{}` is a flag, it has no parts",
                path.line,
                path.written_upto(at)
            )),
            (ModelEnd::List(items), Step::Key(_)) => match items.part(NAME) {
                Some(Part::Value) => Ok(ModelEnd::Record(items)),
                _ => Err(items_without_names_text(path, at, model, items)),
            },
            (ModelEnd::List(_), _) => Err(format!(
                "`{path}` (line {}): `{}` is a list; walk it with `{{= for … in {} =}}`",
                path.line,
                path.written_upto(at),
                path.written_upto(at)
            )),
        },
    )
}

/// The part a list's item is picked by (`tables.tables[t.parent]`).
const NAME: &str = "name";

/// "`t.inlined[x]` (line 1): an inlined value of `tables` has no name to pick it by; walk
/// `t.inlined` with `{= for … in t.inlined =}`".
fn items_without_names_text(
    path: &Path<'_>,
    at: usize,
    model: &ModelRecord,
    items: &Schema,
) -> String {
    let list = path.written_upto(at);
    format!(
        "`{}` (line {}): {} has no {NAME} to pick it by; walk `{list}` with \
         `{{= for … in {list} =}}`",
        path.written_upto(at + 1),
        path.line,
        items.called_in(&model.input)
    )
}

/// "`t.colour` (line 3): a type of `root` has depth, fields, …".
fn no_such_part_text(path: &Path<'_>, model: &ModelRecord, schema: &Schema) -> String {
    format!(
        "`{path}` (line {}): {} has {}",
        path.line,
        schema.called_in(&model.input),
        schema.part_names().join(", ")
    )
}

/// "`{= root =}` (line 1): write `root.name`: `root` is a model".
fn bare_record_text(path: &Path<'_>, model: &ModelRecord, schema: &Schema) -> String {
    let what = match schema.called {
        "" => "a model".to_string(),
        _ => schema.called_in(&model.input),
    };
    format!(
        "`{{= {path} =}}` (line {}): write `{path}.name`: `{path}` is {what}",
        path.line
    )
}

/// `f.name`: a part of the item's pattern, or `optional`, and nothing after it.
fn item_path(path: &Path<'_>, list: &str, names: &BodyNames) -> Result<(), String> {
    let Some(pattern) = names.list_pattern(list) else {
        return Ok(());
    };
    let parts = pattern.item_parts();
    match path.steps.first() {
        None => Ok(()),
        Some(Step::Field(part)) if parts.contains(part) => nothing_after(path, 1),
        Some(_) => Err(format!(
            "`{path}` (line {}): an item of `{list}` has the parts {}",
            path.line,
            parts.join(", ")
        )),
    }
}

/// `loop.last`: one of `first`, `last`, `index`.
fn loop_path(path: &Path<'_>) -> Result<(), String> {
    match path.steps.as_slice() {
        [Step::Field(part)] if LOOP_PARTS.contains(part) => Ok(()),
        _ => Err(format!(
            "`{path}` (line {}): `{LOOP}` has the parts {}",
            path.line,
            LOOP_PARTS.join(", ")
        )),
    }
}

/// An input or derived name stands alone: it is text (or, for a list input, a list).
fn plain_name_path(path: &Path<'_>, names: &BodyNames) -> Result<(), String> {
    match path.steps.is_empty() {
        true => Ok(()),
        false => {
            let sort = match names.list_pattern(path.root) {
                Some(_) => "a list",
                None => "text",
            };
            Err(format!(
                "`{path}` (line {}): `{}` is {sort}, it has no parts",
                path.line, path.root
            ))
        }
    }
}

/// `kinds[f.kind].rust`: a lookup by a key every row answers (see `key_is_checked_against`),
/// then a column every row has.
fn table_path(
    path: &Path<'_>,
    rows: &Rows,
    scope: &Scope<'_, '_>,
    names: &BodyNames,
) -> Result<(), String> {
    let table = path.root;
    let Some(Step::Key(key)) = path.steps.first() else {
        return Err(format!(
            "`{path}` (line {}): `{table}` is a table: look a row up with `{table}[f.part]`",
            path.line
        ));
    };
    key_is_checked_against(key, table, path, scope, names)?;
    let column = match path.steps.get(1) {
        Some(Step::Field(column)) => *column,
        _ => {
            return Err(format!(
                "`{path}` (line {}): a row of `{table}` is read by a column (`{}.column`)",
                path.line,
                path.written_upto(1)
            ));
        }
    };
    if let Some((row, _)) = rows.iter().find(|(_, cells)| !cells.contains_key(column)) {
        return Err(format!(
            "`{path}` (line {}): row `{row}` of table `{table}` has no `{column}`",
            path.line
        ));
    }
    nothing_after(path, 2)
}

/// A lookup's key must be one every row of the table answers: an item's part that `keys_of`
/// checks against the table, or a model part marked as a kind (`f.kind`) looked up in
/// `model.toml`'s kinds table.
///
/// Example: `{= kinds[f.name].rust =}` over a model field is refused with "`f.name` is not a
/// kind; look up the `kind` of a field or a column (`f.kind`, `c.kind`)".
fn key_is_checked_against(
    key: &Path<'_>,
    table: &str,
    path: &Path<'_>,
    scope: &Scope<'_, '_>,
    names: &BodyNames,
) -> Result<(), String> {
    if let Some(model) = model_record(key.root, scope, names) {
        return model_key_is_a_kind(key, table, path, &model, names);
    }
    let checked = match (list_walked_by(scope, key.root), key.steps.as_slice()) {
        (Some(list), [Step::Field(part)]) => names
            .keys_of(&list.to_string())
            .is_some_and(|keys_of| keys_of.get(*part).is_some_and(|known| known == table)),
        _ => false,
    };
    match checked {
        true => Ok(()),
        false => Err(unchecked_key_text(key, table, path)),
    }
}

/// A key read from the model: it must end on a kind, and the table must be the kinds table.
fn model_key_is_a_kind(
    key: &Path<'_>,
    table: &str,
    path: &Path<'_>,
    model: &ModelRecord,
    names: &BodyNames,
) -> Result<(), String> {
    let is_a_kind = matches!(model_end(key, model), Ok(ModelEnd::KindKey));
    match (is_a_kind, names.kinds_table()) {
        (true, Some(kinds)) if kinds == table => Ok(()),
        (true, _) => Err(unchecked_key_text(key, table, path)),
        (false, _) => Err(not_a_kind_text(key, path)),
    }
}

/// "`{= kinds[f.name].rust =}` (line 2): `f.name` is not a kind; look up the `kind` of a field
/// or a column (`f.kind`, `c.kind`)": a model field's and a table column's kind both are.
fn not_a_kind_text(key: &Path<'_>, path: &Path<'_>) -> String {
    format!(
        "`{{= {path} =}}` (line {}): `{key}` is not a kind; look up the `kind` of a field or a \
         column (`f.kind`, `c.kind`)",
        path.line
    )
}

/// "`kinds[x]` (line 1): `x` is not checked against `kinds`; look up a part keys_of names, or a
/// model field's kind".
fn unchecked_key_text(key: &Path<'_>, table: &str, path: &Path<'_>) -> String {
    let named = match key.steps.last() {
        Some(Step::Field(part)) => (*part).to_string(),
        _ => key.to_string(),
    };
    format!(
        "`{}` (line {}): `{named}` is not checked against `{table}`; look up a part keys_of \
         names, or a model field's kind",
        path.written_upto(1),
        path.line
    )
}

/// The steps from `from` on must not be there: what is before them is text.
fn nothing_after(path: &Path<'_>, from: usize) -> Result<(), String> {
    match path.steps.len() > from {
        false => Ok(()),
        true => Err(format!(
            "`{path}` (line {}): `{}` is text, it has no parts",
            path.line,
            path.written_upto(from)
        )),
    }
}

impl BodyNames<'_> {
    /// The item pattern of the list input with this name.
    fn list_pattern(&self, name: &str) -> Option<&ItemPattern> {
        self.list_kind(name).map(|(pattern, _)| pattern)
    }

    /// The `keys_of` of the list input with this name.
    fn keys_of(&self, name: &str) -> Option<&BTreeMap<String, String>> {
        self.list_kind(name).map(|(_, keys_of)| keys_of)
    }

    fn list_kind(&self, name: &str) -> Option<(&ItemPattern, &BTreeMap<String, String>)> {
        self.generator
            .inputs
            .iter()
            .find(|(input, _)| input == name)
            .and_then(|(_, input)| match &input.kind {
                InputKind::List {
                    pattern, keys_of, ..
                } => Some((pattern, keys_of)),
                _ => None,
            })
    }

    /// The name of `model.toml`'s kinds table, when the project has a `model.toml`.
    fn kinds_table(&self) -> Option<&str> {
        self.generator
            .model
            .as_ref()
            .map(|model| model.kinds.table.as_str())
    }

    /// The schema of the record an input's template value is: a root input's model, a tables
    /// input's tables; `None` for another input, whose value is text.
    fn record_schema_of(&self, name: &str) -> Option<&'static Schema> {
        let (_, input) = self
            .generator
            .inputs
            .iter()
            .find(|(input, _)| input == name)?;
        match &input.kind {
            InputKind::Tables { .. } => Some(&LAYOUT),
            _ if input.is_root() => Some(&ROOT),
            _ => None,
        }
    }

    /// The record a picks input's list holds, when the path is that input alone; with the root
    /// input it ticks over.
    ///
    /// Example: for `methods` (`of = "root"`, `from = "methods"`), a method of `root`.
    fn picks_list(&self, list: &Path<'_>) -> Option<ModelRecord> {
        if !list.steps.is_empty() {
            return None;
        }
        self.picks_schema(list.root)
    }

    /// The schema of a picks input's items, with its root input.
    fn picks_schema(&self, name: &str) -> Option<ModelRecord> {
        let (_, input) = self
            .generator
            .inputs
            .iter()
            .find(|(input, _)| input == name)?;
        match &input.kind {
            InputKind::Picks { of, from, .. } => Some(ModelRecord {
                input: of.clone(),
                schema: ROOT.list_of(from)?,
            }),
            _ => None,
        }
    }

    /// The record `item` is in a template an `each` over a picks input writes.
    fn each_item_record(&self, root: &str) -> Option<ModelRecord> {
        match (root == ITEM, self.each) {
            (true, Some(each)) => self.picks_schema(each),
            _ => None,
        }
    }

    /// The list input an `each` walks, when `root` is its `item`.
    fn each_list_input(&self, root: &str) -> Option<&str> {
        let each = self.each.filter(|_| root == ITEM)?;
        self.list_pattern(each).map(|_| each)
    }

    /// What a name already is, when a loop item may not take it: an input, a derived name or
    /// `loop`.
    fn taken_name(&self, name: &str) -> Option<&'static str> {
        if self.generator.inputs.iter().any(|(input, _)| input == name) {
            Some("an input")
        } else if self.known.contains(&name) {
            Some("a name the generator gives")
        } else if name == LOOP {
            Some("the loop's own record")
        } else {
            None
        }
    }
}
