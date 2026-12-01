//! The load checks of the keys that tick, walk or test a root's model: a picks input's `of`,
//! `from` and `unless`, `remember`, `asked_when`, and an edit's `each` and `when_input`. Each
//! mistake is named with its place in `generator.toml`.

use crate::domain::generator::{Generator, InputKind, Remember};
use crate::domain::inputs::ROOT_FACTS;
use crate::domain::model_schema::{Part, ROOT, Schema};

/// The words a root's fact is written with.
const FACT_VALUES: &[&str] = &["true", "false"];

/// Checks the keys over a root's model; the first problem found is the error.
///
/// Example: `[inputs.methods] type = "picks"`, `of = "writes"` (not a root input) is refused
/// with `[inputs.methods] of = "writes": name a root input before it`.
pub fn check_model_inputs(generator: &Generator) -> Result<(), String> {
    picks_tick_a_list_of_an_earlier_root(generator)?;
    remembered_inputs_have_a_root(generator)?;
    asked_when_tests_earlier_root_facts(generator)?;
    each_walks_picks_or_a_list(generator)?;
    when_input_names_choices_or_facts(generator)
}

/// A picks input's `of` is a root input before it, its `from` a list of the model whose items
/// have a `name`, and its `unless` a flag of those items.
fn picks_tick_a_list_of_an_earlier_root(generator: &Generator) -> Result<(), String> {
    for (position, (name, input)) in generator.inputs.iter().enumerate() {
        let InputKind::Picks {
            of, from, unless, ..
        } = &input.kind
        else {
            continue;
        };
        let place = format!("[inputs.{name}]");
        if !root_facts_before(generator, position)
            .iter()
            .any(|(root, _)| root == of)
        {
            return Err(format!(
                "{place} of = \"{of}\": name a root input before it"
            ));
        }
        let Some(items) = ROOT
            .list_of(from)
            .filter(|items| items.part("name").is_some())
        else {
            return Err(not_a_named_list_text(&place, from));
        };
        if let Some(flag) = unless
            && !matches!(items.part(flag), Some(Part::Flag))
        {
            return Err(not_a_flag_text(&place, flag, items, of));
        }
    }
    Ok(())
}

/// `[inputs.methods] from = "name": name a list of the model whose items have a name (…)`.
fn not_a_named_list_text(place: &str, from: &str) -> String {
    let lists: Vec<&str> = ROOT
        .parts
        .iter()
        .filter(|(_, part)| matches!(part, Part::List(items) if items.part("name").is_some()))
        .map(|(name, _)| *name)
        .collect();
    format!(
        "{place} from = \"{from}\": name a list of the model whose items have a name ({})",
        lists.join(", ")
    )
}

/// `[inputs.methods] unless = "name": name a flag of a method of `root` (edit)`.
fn not_a_flag_text(place: &str, flag: &str, items: &Schema, of: &str) -> String {
    let flags: Vec<&str> = items
        .parts
        .iter()
        .filter(|(_, part)| matches!(part, Part::Flag))
        .map(|(name, _)| *name)
        .collect();
    format!(
        "{place} unless = \"{flag}\": name a flag of {} ({})",
        items.called_in(of),
        flags.join(", ")
    )
}

/// A remembered input is kept in a root's record, so a root input comes before it (a picks
/// input's is its `of`); a root or tables input is never remembered.
fn remembered_inputs_have_a_root(generator: &Generator) -> Result<(), String> {
    let remembered = generator
        .inputs
        .iter()
        .filter(|(_, input)| input.remember == Remember::Yes);
    for (name, input) in remembered {
        let place = format!("[inputs.{name}]");
        if input.is_root() || input.lays_out_tables() {
            return Err(format!(
                "{place} remember: a root or tables input is not remembered"
            ));
        }
        if generator.root_input_of(name).is_none() {
            return Err(format!(
                "{place} remember: the value is kept in a root's record; put a root input before it"
            ));
        }
    }
    Ok(())
}

/// `asked_when` names only facts of a root input before the input (`root_shared`), each
/// `true` or `false`.
fn asked_when_tests_earlier_root_facts(generator: &Generator) -> Result<(), String> {
    for (position, (name, input)) in generator.inputs.iter().enumerate() {
        let facts: Vec<String> = root_facts_before(generator, position)
            .into_iter()
            .flat_map(|(_, facts)| facts)
            .collect();
        let place = format!("[inputs.{name}]");
        for (key, value) in &input.asked_when.0 {
            if !facts.contains(key) {
                return Err(format!(
                    "{place} asked_when names `{key}`: it tests a root's facts ({}) of a root \
                     input before it",
                    facts.join(", ")
                ));
            }
            if !FACT_VALUES.contains(&value.as_str()) {
                return Err(format!(
                    "{place} asked_when {key} = \"{value}\": write \"true\" or \"false\""
                ));
            }
        }
    }
    Ok(())
}

/// An `each` names a picks input, or a list input whose items have a `name` part.
fn each_walks_picks_or_a_list(generator: &Generator) -> Result<(), String> {
    for (number, edit) in generator.edits.iter().enumerate() {
        let Some(each) = edit.each() else {
            continue;
        };
        let place = format!("[[edits]] {}", number + 1);
        let input = generator
            .inputs
            .iter()
            .find(|(name, _)| name == each)
            .map(|(_, input)| &input.kind);
        match input {
            Some(InputKind::Picks { .. }) => {}
            Some(InputKind::List { pattern, .. }) if pattern.has_part("name") => {}
            Some(InputKind::List { .. }) => {
                return Err(format!(
                    "{place}: each = \"{each}\": the list's items need a part `name`"
                ));
            }
            _ => {
                return Err(format!(
                    "{place}: each = \"{each}\": name a picks or list input"
                ));
            }
        }
    }
    Ok(())
}

/// A `when_input` names an input with choices (each value one of them, or `""` for not asked)
/// or a root's fact (each value `true` or `false`).
fn when_input_names_choices_or_facts(generator: &Generator) -> Result<(), String> {
    let facts: Vec<String> = root_facts_before(generator, generator.inputs.len())
        .into_iter()
        .flat_map(|(_, facts)| facts)
        .collect();
    for (number, edit) in generator.edits.iter().enumerate() {
        let place = format!("[[edits]] {}", number + 1);
        for (key, values) in &edit.when_input().0 {
            let choices = generator
                .inputs
                .iter()
                .find(|(name, _)| name == key)
                .and_then(|(_, input)| match &input.kind {
                    InputKind::Fixed { choices } => Some(choices),
                    _ => None,
                });
            let refused = match (choices, facts.contains(key)) {
                (Some(choices), _) => values
                    .iter()
                    .find(|value| !value.is_empty() && !choices.contains(value))
                    .map(|value| not_a_choice_text(&place, key, value, choices)),
                (None, true) => values
                    .iter()
                    .find(|value| !FACT_VALUES.contains(&value.as_str()))
                    .map(|value| {
                        format!(
                            "{place}: when_input {key} = \"{value}\": write \"true\" or \"false\""
                        )
                    }),
                (None, false) => Some(format!(
                    "{place}: when_input names `{key}`: name an input with choices or a root's \
                     fact ({})",
                    facts.join(", ")
                )),
            };
            if let Some(why) = refused {
                return Err(why);
            }
        }
    }
    Ok(())
}

/// `[[edits]] 2: when_input writes = "anyone" is not one of its choices (…) or "" (not asked)`.
fn not_a_choice_text(place: &str, key: &str, value: &str, choices: &[String]) -> String {
    format!(
        "{place}: when_input {key} = \"{value}\" is not one of its choices ({}) or \"\" (not \
         asked)",
        choices.join(", ")
    )
}

/// Each root input among the first `count` inputs, with its facts' names (`root_shared`, …).
fn root_facts_before(generator: &Generator, count: usize) -> Vec<(String, Vec<String>)> {
    generator.inputs[..count]
        .iter()
        .filter(|(_, input)| input.is_root())
        .map(|(name, _)| {
            let facts = ROOT_FACTS
                .iter()
                .map(|fact| format!("{name}_{fact}"))
                .collect();
            (name.clone(), facts)
        })
        .collect()
}
