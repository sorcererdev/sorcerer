//! The checks that look across a generator's file: its language is the project's, every enum
//! names a query that only uses earlier inputs, every template parses as a template and uses
//! names the generator gives, and every hole has one kind and one plain instruction, of a kind
//! the language has.

use std::collections::BTreeMap;

use regex::Regex;
use sorcerer_core::domain::language::Languages;
use sorcerer_core::domain::template_blocks::{Node, holes_in, parse_body};
use sorcerer_core::domain::templates::{Piece, fill, pieces};

use crate::domain::aggregate_text::no_model_toml_text;
use crate::domain::anchor::Anchor;
use crate::domain::generator::{
    Edit, EditBody, FILES_DIR, Generator, HoleSource, InputKind, ROOTS, Suggestion,
};
use crate::domain::generator_problems::function_style_text;
use crate::domain::hole_values::{NOT_IN_AN_INSTRUCTION, holes_stood_in, is_plain_instruction};
use crate::domain::holes_table::{holes_table, missing_kind_text};
use crate::domain::inputs::{ITEM, PROJECT, TIMESTAMP, root_pair_names};
use crate::domain::list_items::{AppliesWhen, FlagSpelling, PartKeys};
use crate::domain::model_input_checks::check_model_inputs;
use crate::domain::tables::TABLES_FILE;
use crate::domain::template_checks::{BodyNames, check_body};

/// A problem the checks found: the generator's file it is in, and the sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckProblem {
    pub file: String,
    pub why: String,
}

const GENERATOR_FILE: &str = "generator.toml";

/// Checks a generator read from its file against itself and the project's languages; the first
/// problem found is the error.
///
/// Example: an enum input `service` whose query's glob uses the input `command`, which comes
/// after it, is refused with
/// `[query.services] glob: a query naming an input not yet given (command, before service)`.
pub fn check_generator(generator: &Generator, languages: &Languages) -> Result<(), CheckProblem> {
    in_generator_file(language_is_known(generator, languages))?;
    in_generator_file(no_query_is_named_roots(generator))?;
    in_generator_file(enums_name_queries_over_earlier_inputs(generator))?;
    in_generator_file(tables_inputs_lay_out_an_earlier_root(generator))?;
    in_generator_file(check_model_inputs(generator))?;
    in_generator_file(defaults_name_earlier_inputs(generator))?;
    in_generator_file(edit_templates_exist(generator))?;
    in_generator_file(names_and_values_are_plain(generator))?;
    in_generator_file(inserts_are_well_formed(generator))?;
    in_generator_file(keys_of_name_tables(generator))?;
    in_generator_file(flag_words_and_applies_when_fit_the_tables(generator))?;
    in_generator_file(except_names_keys_of_the_menu(generator))?;
    in_generator_file(suggestions_name_queries(generator))?;
    tables_are_not_named_like_inputs(generator)?;
    templates_are_well_formed(generator)?;
    in_generator_file(refusals_are_well_formed(generator))?;
    owned_files_have_no_hole_to_fill(generator)?;
    in_generator_file(owned_files_use_no_timestamp(generator))?;
    holes_agree(generator, languages)
}

/// An owned file is written again, whole, at every sync, so a hole someone filled in it would
/// be lost: its template may hold only holes the inputs fill (`source = "derived"`).
///
/// Example: an owned create from `rows.rs.dt`, which holds `{= ? to_rows: block | … =}` and no
/// `[holes.to_rows]`, is refused in `templates/rows.rs.dt` with "the hole to_rows is filled by
/// someone, and [[edits]] 1 owns the file: …".
fn owned_files_have_no_hole_to_fill(generator: &Generator) -> Result<(), CheckProblem> {
    for (at, edit) in generator.edits.iter().enumerate() {
        let EditBody::Template(name) = edit.body() else {
            continue;
        };
        if !edit.is_owned() {
            continue;
        }
        let Some(hole) = generator
            .templates
            .get(name)
            .and_then(|text| first_hole_someone_fills(generator, text))
        else {
            continue;
        };
        return Err(CheckProblem {
            file: format!("templates/{name}"),
            why: owned_hole_text(&hole, at + 1),
        });
    }
    Ok(())
}

/// An owned file is written again at every sync from the inputs `owned.toml` keeps, and the
/// built-in `timestamp` is not one of them (a sync is not a generation and issues none), so its
/// path and template may not use it, unless the generator declares an input of that name.
///
/// Example: an owned create at `migrations/{= timestamp =}_rows.sql` is refused with
/// `[[edits]] 1: owned = true goes without the built-in timestamp: …`.
fn owned_files_use_no_timestamp(generator: &Generator) -> Result<(), String> {
    if generator.inputs.iter().any(|(name, _)| name == TIMESTAMP) {
        return Ok(());
    }
    let uses_timestamp = |text: &str| {
        Regex::new(r"\{=(?:[^=]|=[^}])*\btimestamp\b").is_ok_and(|tag| tag.is_match(text))
    };
    for (at, edit) in generator.edits.iter().enumerate() {
        if !edit.is_owned() {
            continue;
        }
        let template = match edit.body() {
            EditBody::Template(name) => generator.templates.get(name).map(String::as_str),
            EditBody::Text(text) => Some(text.as_str()),
            EditBody::Copy(_) => None,
        };
        if uses_timestamp(edit.path()) || template.is_some_and(uses_timestamp) {
            return Err(owned_timestamp_text(at + 1));
        }
    }
    Ok(())
}

fn owned_timestamp_text(edit: usize) -> String {
    format!(
        "[[edits]] {edit}: owned = true goes without the built-in timestamp: spellbook sync writes \
         an owned file again from the inputs owned.toml keeps, and a sync issues no timestamp"
    )
}

/// The first hole of a template that the inputs do not fill, by its name as written.
fn first_hole_someone_fills(generator: &Generator, template: &str) -> Option<String> {
    let stood = holes_stood_in(template).ok()?;
    let nodes = parse_body(&stood.text).ok()?;
    holes_in(&nodes).into_iter().find_map(|hole| {
        let Node::Hole { name, .. } = hole else {
            return None;
        };
        let written = stood.written_name(name);
        match generator.holes.get(written) {
            Some(HoleSource::Derived { .. }) => None,
            _ => Some(written.to_string()),
        }
    })
}

fn owned_hole_text(hole: &str, edit: usize) -> String {
    format!(
        "the hole {hole} is filled by someone, and [[edits]] {edit} owns the file: spellbook \
         writes an owned file again at every sync, so the filling would be lost (fill it from \
         the inputs with [holes.{hole}] source = \"derived\", or drop owned = true)"
    )
}

fn in_generator_file(result: Result<(), String>) -> Result<(), CheckProblem> {
    result.map_err(|why| CheckProblem {
        file: GENERATOR_FILE.into(),
        why,
    })
}

fn language_is_known(generator: &Generator, languages: &Languages) -> Result<(), String> {
    match languages.get(&generator.language) {
        Some(_) => Ok(()),
        None => Err(format!(
            "language = \"{}\" is not a language of this project (it has: {})",
            generator.language,
            languages.names().join(", ")
        )),
    }
}

/// `roots` is spellbook's own query, so a generator's `[query.roots]` would hide it.
fn no_query_is_named_roots(generator: &Generator) -> Result<(), String> {
    match generator.queries.contains_key(ROOTS) {
        true => Err(format!(
            "[query.{ROOTS}]: `{ROOTS}` is spellbook's own query (the aggregates model.toml \
             finds); name yours something else"
        )),
        false => Ok(()),
    }
}

/// Every enum names a query of the generator whose globs use only the inputs before it, or
/// spellbook's own `roots`, which needs the project's `model.toml`.
fn enums_name_queries_over_earlier_inputs(generator: &Generator) -> Result<(), String> {
    for (position, (name, input)) in generator.inputs.iter().enumerate() {
        let InputKind::Enum { one_of, .. } = &input.kind else {
            continue;
        };
        if one_of == ROOTS {
            let place = format!("[inputs.{name}] one_of = \"{ROOTS}\"");
            roots_have_a_model(generator, &place)?;
            if input.optional {
                return Err(format!(
                    "{place} cannot be optional: a template reads its model"
                ));
            }
            continue;
        }
        let query = generator.queries.get(one_of).ok_or_else(|| {
            format!("[inputs.{name}] one_of = \"{one_of}\" names no [query.{one_of}]")
        })?;
        let earlier: Vec<&str> = generator.inputs[..position]
            .iter()
            .map(|(earlier, _)| earlier.as_str())
            .collect();
        let templates = std::iter::once(("glob", &query.glob))
            .chain(query.exclude.iter().map(|exclude| ("exclude", exclude)));
        for (key, template) in templates {
            for used in value_names(template, &format!("[query.{one_of}] {key}"))? {
                if !earlier.contains(&used) {
                    return Err(format!(
                        "[query.{one_of}] {key}: a query naming an input not yet given ({used}, before {name})"
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Every tables input names, in `of`, a root input before it; it is never optional (a
/// template always reads its tables), and `model.toml` has the `[tables]` conventions it lays
/// tables out by.
///
/// Example: `[inputs.tables] of = "aggregate"` with no input `aggregate` before it is refused
/// with `[inputs.tables] of = "aggregate": no root input of that name comes before it`.
fn tables_inputs_lay_out_an_earlier_root(generator: &Generator) -> Result<(), String> {
    for (position, (name, input)) in generator.inputs.iter().enumerate() {
        let InputKind::Tables { of } = &input.kind else {
            continue;
        };
        let place = format!("[inputs.{name}]");
        let root_before = generator.inputs[..position]
            .iter()
            .any(|(earlier, found)| earlier == of && found.is_root());
        if !root_before {
            return Err(no_root_before_text(&place, of));
        }
        if input.optional {
            return Err(optional_tables_text(&place));
        }
        roots_have_a_model(generator, &place)?;
        if generator
            .model
            .as_ref()
            .is_some_and(|model| model.tables.is_none())
        {
            return Err(no_tables_section_text(&place));
        }
    }
    Ok(())
}

fn no_root_before_text(place: &str, of: &str) -> String {
    format!(
        "{place} of = \"{of}\": no root input of that name comes before it (a tables input lays \
         out the aggregate a root input names)"
    )
}

fn optional_tables_text(place: &str) -> String {
    format!("{place} cannot be optional: a template always reads its tables")
}

fn no_tables_section_text(place: &str) -> String {
    format!(
        "{place} lays out tables, and model.toml has no [tables] (the conventions that name \
         tables and columns)"
    )
}

/// What reads `roots` (at `place`) needs the project's `model.toml`, which says where
/// aggregates live.
fn roots_have_a_model(generator: &Generator, place: &str) -> Result<(), String> {
    match generator.model {
        Some(_) => Ok(()),
        None => Err(format!(
            "{place} reads the aggregates, and {}",
            no_model_toml_text()
        )),
    }
}

/// A default is filled before the inputs after it are known, so it may name only the built-ins
/// and the inputs before its own.
///
/// Example: `[inputs.app] default = "{= command =}"` with `command` declared after `app` is
/// refused with `[inputs.app] default: `command` is not an input before app (a default may use
/// project, timestamp and the inputs before it)`.
fn defaults_name_earlier_inputs(generator: &Generator) -> Result<(), String> {
    for (position, (name, input)) in generator.inputs.iter().enumerate() {
        let Some(default) = &input.default else {
            continue;
        };
        let place = format!("[inputs.{name}] default");
        let earlier: Vec<&str> = generator.inputs[..position]
            .iter()
            .map(|(earlier, _)| earlier.as_str())
            .chain([PROJECT, TIMESTAMP])
            .collect();
        if let Some(used) = value_names(default, &place)?
            .into_iter()
            .find(|used| !earlier.contains(used))
        {
            return Err(format!(
                "{place}: `{used}` is not an input before {name} (a default may use project, \
                 timestamp and the inputs before it)"
            ));
        }
    }
    Ok(())
}

/// Every `template` names a file in `templates/`, every `copy` a file in `files/`.
fn edit_templates_exist(generator: &Generator) -> Result<(), String> {
    for (number, edit) in generator.edits.iter().enumerate() {
        let missing = match edit.body() {
            EditBody::Template(template) if !generator.templates.contains_key(template) => {
                format!("template \"{template}\" is not a file in templates/")
            }
            EditBody::Copy(file) if !generator.files.contains_key(file) => {
                format!("copy \"{FILES_DIR}/{file}\" is not a file in {FILES_DIR}/")
            }
            _ => continue,
        };
        return Err(format!("[[edits]] {}: {missing}", number + 1));
    }
    Ok(())
}

/// Paths, derived names, derived holes and notes are templates of values only, over names the
/// generator gives; an `each` edit's templates and a picks input's `made` may also use `item`.
fn names_and_values_are_plain(generator: &Generator) -> Result<(), String> {
    let names = known_names(generator);
    let known: Vec<&str> = names.iter().map(String::as_str).collect();
    let with_item: Vec<&str> = known.iter().copied().chain([ITEM]).collect();
    for (place, template) in templates_with_item(generator) {
        for used in value_names(&template, &place)? {
            refuse_unknown_name(used, &with_item, &place)?;
        }
    }
    let paths = generator
        .edits
        .iter()
        .enumerate()
        .filter(|(_, edit)| edit.each().is_none())
        .flat_map(|(number, edit)| insert_templates(number, edit));
    let derives = generator
        .derive
        .iter()
        .map(|(name, template)| (format!("[derive] {name}"), template.clone()));
    let holes = generator
        .holes
        .iter()
        .filter_map(|(name, source)| match source {
            HoleSource::Derived { value } => Some((format!("[holes.{name}] value"), value.clone())),
            HoleSource::Filled { .. } => None,
        });
    let notes = generator
        .notes_after
        .iter()
        .map(|note| ("[notes] after".to_string(), note.clone()));
    let uses = generator
        .uses
        .iter()
        .enumerate()
        .filter_map(|(number, used)| {
            let place = format!("[[uses]] {} unless.exists", number + 1);
            used.unless_exists.clone().map(|path| (place, path))
        });
    for (place, template) in paths.chain(derives).chain(holes).chain(notes).chain(uses) {
        for used in value_names(&template, &place)? {
            refuse_unknown_name(used, &known, &place)?;
        }
    }
    Ok(())
}

/// The templates of values that may use `item`, each with where it is: an `each` edit's, and
/// each picks input's `made`.
fn templates_with_item(generator: &Generator) -> Vec<(String, String)> {
    let each_edits = generator
        .edits
        .iter()
        .enumerate()
        .filter(|(_, edit)| edit.each().is_some())
        .flat_map(|(number, edit)| insert_templates(number, edit));
    let made = generator
        .inputs
        .iter()
        .filter_map(|(name, input)| match &input.kind {
            InputKind::Picks {
                made: Some(made), ..
            } => Some((format!("[inputs.{name}] made"), made.clone())),
            _ => None,
        });
    each_edits.chain(made).collect()
}

/// An edit's templates of values, each with where it is: the path, and an insert's phrases,
/// `unless` and `when`.
fn insert_templates(number: usize, edit: &Edit) -> Vec<(String, String)> {
    let place = |key: &str| format!("[[edits]] {} {key}", number + 1);
    let mut found = vec![(place(edit.word()), edit.path().to_string())];
    if let Edit::Insert {
        at, unless, when, ..
    } = edit
    {
        found.extend(at.iter().map(|phrase| (place("at"), phrase.clone())));
        found.extend(unless.iter().map(|regex| (place("unless"), regex.clone())));
        found.extend(when.iter().map(|phrase| (place("when"), phrase.clone())));
    }
    found
}

/// Each insert's phrases read (those with no `{= =}` now, the rest once filled at plan time),
/// its `unless` compiles once filled with stand-in values, and its text uses only known names.
fn inserts_are_well_formed(generator: &Generator) -> Result<(), String> {
    let names = known_names(generator);
    let known: Vec<&str> = names.iter().map(String::as_str).collect();
    let stand_ins: Vec<(&str, &str)> = known.iter().map(|name| (*name, "x")).collect();
    for (number, edit) in generator.edits.iter().enumerate() {
        let Edit::Insert {
            at,
            body,
            unless,
            when,
            ..
        } = edit
        else {
            continue;
        };
        let place = |key: &str| format!("[[edits]] {} {key}", number + 1);
        for (key, phrase) in at
            .iter()
            .map(|p| ("at", p))
            .chain(when.iter().map(|p| ("when", p)))
        {
            if !phrase.contains("{=") {
                Anchor::parse(phrase).map_err(|why| format!("{}: {why}", place(key)))?;
            }
        }
        if let Some(regex) = unless {
            let filled =
                fill(regex, &stand_ins).map_err(|why| format!("{}: {why}", place("unless")))?;
            Regex::new(&filled).map_err(|e| {
                let why = e
                    .to_string()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                format!(
                    "{}: the regex `{regex}` does not compile ({why})",
                    place("unless")
                )
            })?;
        }
        if let EditBody::Text(text) = body {
            body_is_well_formed(generator, text, &known, None)
                .map_err(|why| format!("{}: {why}", place("text")))?;
        }
    }
    Ok(())
}

/// Every `query:<name>` a list part suggests, and every query its `must_exist` reads, names a
/// `[query.<name>]` of the generator.
///
/// Example: `suggest = ["query:tables"]` with no `[query.tables]` is refused with
/// `[inputs.fields.parts.extra] suggest: `query:tables` names no [query.tables]`.
fn suggestions_name_queries(generator: &Generator) -> Result<(), String> {
    for (name, input) in &generator.inputs {
        let InputKind::List { parts, .. } = &input.kind else {
            continue;
        };
        for (part, hints) in parts {
            let unknown = hints
                .suggest
                .iter()
                .find_map(|suggestion| match suggestion {
                    Suggestion::Query(query) if !has_query(generator, query) => Some(query),
                    _ => None,
                });
            if let Some(query) = unknown {
                return Err(format!(
                    "[inputs.{name}.parts.{part}] suggest: `query:{query}` names no [query.{query}]"
                ));
            }
            if let Some(must) = &hints.must_exist
                && !has_query(generator, &must.query)
            {
                return Err(format!(
                    "[inputs.{name}.parts.{part}] must_exist: query = \"{}\" names no [query.{}]",
                    must.query, must.query
                ));
            }
        }
    }
    Ok(())
}

/// Whether a generator has a query of this name: one of its own, or `roots` when the project
/// has a `model.toml`.
fn has_query(generator: &Generator, query: &str) -> bool {
    generator.queries.contains_key(query) || (query == ROOTS && generator.model.is_some())
}

/// Every list input's `keys_of` names a table `tables.toml` has.
fn keys_of_name_tables(generator: &Generator) -> Result<(), String> {
    for (name, input) in &generator.inputs {
        let InputKind::List { keys_of, .. } = &input.kind else {
            continue;
        };
        if let Some(table) = keys_of
            .values()
            .find(|table| generator.tables.rows(table).is_none())
        {
            return Err(format!(
                "[inputs.{name}]: keys_of names table `{table}`, which {TABLES_FILE} does not have"
            ));
        }
    }
    Ok(())
}

/// A table named like an input would hide it in a template.
fn tables_are_not_named_like_inputs(generator: &Generator) -> Result<(), CheckProblem> {
    match generator
        .tables
        .names()
        .find(|table| generator.inputs.iter().any(|(input, _)| input == table))
    {
        Some(table) => Err(CheckProblem {
            file: TABLES_FILE.into(),
            why: format!(
                "{TABLES_FILE}: table `{table}` has the name of an input of generator `{}`; rename one",
                generator.id
            ),
        }),
        None => Ok(()),
    }
}

/// Every template is well formed over the names the generator gives; one an `each` edit writes
/// may also read `item`, an item of the input it walks.
fn templates_are_well_formed(generator: &Generator) -> Result<(), CheckProblem> {
    let names = known_names(generator);
    let known: Vec<&str> = names.iter().map(String::as_str).collect();
    let with_item: Vec<&str> = known.iter().copied().chain([ITEM]).collect();
    for (file, text) in &generator.templates {
        let each = each_writing(generator, file);
        let names = match each {
            Some(_) => &with_item,
            None => &known,
        };
        body_is_well_formed(generator, text, names, each).map_err(|why| CheckProblem {
            file: format!("templates/{file}"),
            why,
        })?;
    }
    Ok(())
}

/// Each `[[refuse]]` reads as the template it is (its loops around its condition and its
/// sentence), every name and part in it one the generator gives, and holds no hole: a refusal
/// is said, never filled.
///
/// Example: `when = "t.nested"` over `tables.tables` is refused in `[[refuse]] 1` with the
/// sentence a template naming `t.nested` gets.
fn refusals_are_well_formed(generator: &Generator) -> Result<(), String> {
    let names = known_names(generator);
    let known: Vec<&str> = names.iter().map(String::as_str).collect();
    generator
        .refusals
        .iter()
        .enumerate()
        .try_for_each(|(index, refusal)| {
            let template = refusal.template();
            let has_a_hole = !holes_in(&parse_body(&holes_stood_in(&template)?.text)?).is_empty();
            let checked = match has_a_hole {
                false => body_is_well_formed(generator, &template, &known, None),
                true => Err(hole_in_a_refusal_text()),
            };
            checked.map_err(|why| format!("[[refuse]] {}: {why}", index + 1))
        })
}

fn hole_in_a_refusal_text() -> String {
    "a refusal is said, not filled: write its sentence without a hole".to_string()
}

/// The input an `each` edit that writes this template walks; `None` when no `each` edit
/// writes it.
fn each_writing<'g>(generator: &'g Generator, template: &str) -> Option<&'g str> {
    generator.edits.iter().find_map(|edit| match edit.body() {
        EditBody::Template(name) if name == template => edit.each(),
        _ => None,
    })
}

/// A template body reads as a tree, and every name, part, loop, lookup and hole in it is one
/// the generator gives (see [`check_body`]); so do the values inside each hole tag, each inside
/// checked as a body of its own. Only a template an `each` edit writes may put values in a
/// hole's name.
fn body_is_well_formed(
    generator: &Generator,
    text: &str,
    known: &[&str],
    each: Option<&str>,
) -> Result<(), String> {
    refuse_function_style(text)?;
    let stood = holes_stood_in(text)?;
    let nodes = parse_body(&stood.text)?;
    refuse_braced_name(text, known)?;
    let names = BodyNames {
        generator,
        known,
        each,
    };
    check_body(&nodes, &names)?;
    if let (None, Some(name)) = (each, stood.names_with_values().next()) {
        return Err(values_in_a_hole_name_text(name));
    }
    stood.insides.iter().try_for_each(|inside| {
        let nodes = parse_body(inside)?;
        check_body(&nodes, &names)
    })
}

/// "the hole `refuse_{= root|snake =}` has values in its name: only a template an `each` edit
/// writes may name a hole after its item".
fn values_in_a_hole_name_text(name: &str) -> String {
    format!(
        "the hole `{name}` has values in its name: only a template an `each` edit writes may \
         name a hole after its item"
    )
}

/// `{= pascalCase(command) =}` is olifant's style: say the filter to write instead.
fn refuse_function_style(text: &str) -> Result<(), String> {
    let tag = Regex::new(r"\{=(.*?)=\}").expect("regex");
    let found = tag.captures_iter(text).find_map(|found| {
        let written = found[1].split('|').next().unwrap_or_default().trim();
        function_style_text(written)
    });
    match found {
        Some(why) => Err(why),
        None => Ok(()),
    }
}

/// `{{ name }}` is text (an askama or Jinja page writes it), but around a name the generator
/// gives it is almost surely the value meant, written in another template language.
///
/// Example: in a generator with the input `page`, `{{ page }}` is refused with the sentence
/// saying to write `{= page =}`; `{{ title }}` is written as it is.
fn refuse_braced_name(text: &str, known: &[&str]) -> Result<(), String> {
    let braced = Regex::new(r"\{\{\s*([A-Za-z_][A-Za-z0-9_]*)\s*(\|[^}]*)?\}\}").expect("regex");
    match braced
        .captures_iter(text)
        .map(|found| found.get(1).map_or("", |name| name.as_str()))
        .find(|name| known.contains(name))
    {
        Some(name) => Err(format!(
            "`{{{{ {name} }}}}` is written as it is; to put the value of {name} here write {{= {name} =}} \
             (a page whose own variable is called {name} needs the input named otherwise)"
        )),
        None => Ok(()),
    }
}

/// Every hole name has one kind and one instruction across the templates; the instruction is
/// plain text; a hole no `[holes.X]` fills has a kind the generator's language has.
fn holes_agree(generator: &Generator, languages: &Languages) -> Result<(), CheckProblem> {
    let mut seen: BTreeMap<String, (String, String, String)> = BTreeMap::new();
    for (file, text) in &generator.templates {
        let in_template = |why: String| CheckProblem {
            file: format!("templates/{file}"),
            why,
        };
        let stood = holes_stood_in(text).map_err(in_template)?;
        let nodes = parse_body(&stood.text).map_err(in_template)?;
        for hole in holes_in(&nodes) {
            let Node::Hole {
                name,
                kind,
                instruction,
                ..
            } = *hole
            else {
                continue;
            };
            instruction_is_plain(name, instruction).map_err(in_template)?;
            let name = stood.written_name(name);
            match seen.get(name) {
                Some((first_file, first_kind, first_instruction))
                    if (first_kind.as_str(), first_instruction.as_str()) != (kind, instruction) =>
                {
                    return Err(in_template(two_ways_text(name, first_file)));
                }
                Some(_) => {}
                None => {
                    if !generator.holes.contains_key(name) {
                        kind_is_known(generator, languages, kind).map_err(in_template)?;
                    }
                    let first = (file.clone(), kind.to_string(), instruction.to_string());
                    seen.insert(name.to_string(), first);
                }
            }
        }
    }
    Ok(())
}

fn kind_is_known(generator: &Generator, languages: &Languages, kind: &str) -> Result<(), String> {
    let Some(language) = languages.get(&generator.language) else {
        return Ok(());
    };
    let table = holes_table(language).map_err(|e| e.to_string())?;
    match table.kinds.contains_key(kind) {
        true => Ok(()),
        false => Err(missing_kind_text(&language.name, kind, &table)),
    }
}

/// A placeholder puts the instruction inside a string literal (in Rust a format string), so it may
/// not hold a quote, a backslash, a new line, a brace or another template.
fn instruction_is_plain(name: &str, instruction: &str) -> Result<(), String> {
    match is_plain_instruction(instruction) {
        true => Ok(()),
        false => Err(format!(
            "the hole {name}'s instruction must be plain text: {NOT_IN_AN_INSTRUCTION}"
        )),
    }
}

fn two_ways_text(name: &str, first_file: &str) -> String {
    format!(
        "the hole {name} is written with another kind or instruction in templates/{first_file}; \
         one hole has one kind and one instruction"
    )
}

/// The names a template may use: the inputs, each root input's feature, file and facts
/// (`root_feature`, `root_file`, `root_shared`, …), the built-ins `project` and `timestamp`, and the derived
/// names.
fn known_names(generator: &Generator) -> Vec<String> {
    let features = generator
        .inputs
        .iter()
        .filter(|(_, input)| input.is_root())
        .flat_map(|(name, _)| root_pair_names(name));
    generator
        .inputs
        .iter()
        .map(|(name, _)| name.clone())
        .chain(features)
        .chain([PROJECT.to_string(), TIMESTAMP.to_string()])
        .chain(generator.derive.iter().map(|(name, _)| name.clone()))
        .collect()
}

/// The value names a template of values uses; a hole there is an error.
fn value_names<'t>(template: &'t str, place: &str) -> Result<Vec<&'t str>, String> {
    pieces(template)
        .map_err(|why| format!("{place}: {why}"))?
        .into_iter()
        .filter_map(|piece| match piece {
            Piece::Text(_) => None,
            Piece::Value { name, .. } => Some(Ok(name)),
            Piece::Hole { name, .. } => Some(Err(format!(
                "{place}: the hole {name} belongs in a template file, not here"
            ))),
        })
        .collect()
}

fn refuse_unknown_name(name: &str, known: &[&str], place: &str) -> Result<(), String> {
    if known.contains(&name) {
        return Ok(());
    }
    let why = function_style_text(name).unwrap_or_else(|| {
        format!(
            "`{name}` is not an input or a derived name (they are: {})",
            known.join(", ")
        )
    });
    Err(format!("{place}: {why}"))
}

/// In every list input, no flag's word is a row of a table a part takes (an item could not tell
/// the flag from the part's value), and every `applies_when` value of a part tied to a table is
/// one of its rows.
///
/// Example: with `keys_of = { kind = "kinds" }` and a row `text` in `kinds`, a flag written
/// `:text` is refused, and so is `applies_when = { kind = "rf" }`.
fn flag_words_and_applies_when_fit_the_tables(generator: &Generator) -> Result<(), String> {
    for (name, input) in &generator.inputs {
        let InputKind::List {
            pattern, keys_of, ..
        } = &input.kind
        else {
            continue;
        };
        let keys = PartKeys {
            keys_of,
            tables: &generator.tables,
        };
        for flag in &pattern.flags {
            let place = format!("[inputs.{name}.flags.{}]", flag.name);
            if let FlagSpelling::Word(word) = &flag.spelling
                && let Some((part, table)) = part_taking(keys, word)
            {
                return Err(format!(
                    "{place}: word \"{word}\" is also a row of [{table}], which part {part} takes; choose another word"
                ));
            }
            applies_when_fits(keys, &flag.applies_when, &place)?;
        }
        for part in &pattern.parts {
            let place = format!("[inputs.{name}.parts.{}]", part.name);
            applies_when_fits(keys, &part.applies_when, &place)?;
        }
    }
    Ok(())
}

/// A part's `except` leaves keys out of a menu, so only a part `keys_of` ties to a table may
/// have one, and each key it names must be a row of that table.
///
/// Example: `[inputs.fields.parts.kind] except = ["rf"]` with no row `rf` in `kinds` is refused
/// with `[inputs.fields.parts.kind] except: "rf" is not a row of [kinds], which part kind
/// takes`.
fn except_names_keys_of_the_menu(generator: &Generator) -> Result<(), String> {
    for (name, input) in &generator.inputs {
        let InputKind::List {
            pattern, keys_of, ..
        } = &input.kind
        else {
            continue;
        };
        let keys = PartKeys {
            keys_of,
            tables: &generator.tables,
        };
        for part in pattern.parts.iter().filter(|part| !part.except.is_empty()) {
            let place = format!("[inputs.{name}.parts.{}] except", part.name);
            let (Some(rows), Some(table)) = (keys.rows(&part.name), keys_of.get(&part.name)) else {
                return Err(format!(
                    "{place}: only a part keys_of ties to a table has a menu to leave keys out of"
                ));
            };
            if let Some(key) = part.except.iter().find(|key| !rows.contains_key(*key)) {
                return Err(format!(
                    "{place}: \"{key}\" is not a row of [{table}], which part {} takes",
                    part.name
                ));
            }
        }
    }
    Ok(())
}

/// The part (and its table) that takes this value as one of its rows, if any.
fn part_taking<'k>(keys: PartKeys<'k>, value: &str) -> Option<(&'k str, &'k str)> {
    keys.keys_of.iter().find_map(|(part, table)| {
        keys.rows(part)
            .is_some_and(|rows| rows.contains_key(value))
            .then_some((part.as_str(), table.as_str()))
    })
}

fn applies_when_fits(
    keys: PartKeys,
    applies_when: &AppliesWhen,
    place: &str,
) -> Result<(), String> {
    for (part, values) in &applies_when.0 {
        let (Some(rows), Some(table)) = (keys.rows(part), keys.keys_of.get(part)) else {
            continue;
        };
        if let Some(value) = values.iter().find(|value| !rows.contains_key(*value)) {
            return Err(format!(
                "{place} applies_when: \"{value}\" is not a row of [{table}], which part {part} takes"
            ));
        }
    }
    Ok(())
}
