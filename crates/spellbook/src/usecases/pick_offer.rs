//! What a picks input offers now, and what a root's record remembers of an input: the two
//! things an input reads from the project beyond its choices.

use std::path::Path;

use sorcerer_core::domain::template_blocks::Datum;
use sorcerer_core::domain::templates::fill;

use crate::domain::aggregate_record::Choice;
use crate::domain::generator::{Generator, Input, InputKind, Remember};
use crate::domain::inputs::{InputStop, Values};
use crate::domain::picks::{OfferedItem, PickOffer, PickState, name_of};
use crate::usecases::choices_for::InputSources;

/// The items of a picks input, each with its state, in the model's order: (1) the list `from`
/// names in the model of the root input `of`; (2) without the items whose `unless` flag is
/// set; (3) each `made` when its `made` file exists, else `left out` when the root's record
/// remembers it so, else `new`. No root given yet offers nothing.
///
/// Example: for `methods` over Workout, with `verbs/workouts/log_set.txt` there and the record
/// saying `left_out = ["add_entry"]`, the offer is `add_entry` (left out) and `log_set` (made);
/// `edit` is never offered (`unless = "edit"`).
pub fn pick_offer(
    sources: &InputSources,
    generator: &Generator,
    before: &Values,
    name: &str,
) -> Result<PickOffer, InputStop> {
    let Some((_, input)) = generator.inputs.iter().find(|(input, _)| input == name) else {
        return Ok(PickOffer::default());
    };
    let InputKind::Picks {
        of,
        from,
        made,
        unless,
    } = &input.kind
    else {
        return Ok(PickOffer::default());
    };
    let Some(model) = before.model(of) else {
        return Ok(PickOffer::default());
    };
    let left_out = remembered(sources, generator, before, name)
        .map(|choice| choice.left_out)
        .unwrap_or_default();
    let items = list_in(model, from)
        .into_iter()
        .filter(|item| !flag_set(item, unless.as_deref()))
        .map(|item| {
            let state = state_of(sources, before, &item, made.as_deref(), &left_out)?;
            Ok(OfferedItem::of(item, state))
        })
        .collect::<Result<_, InputStop>>()?;
    Ok(PickOffer {
        input: name.to_string(),
        items,
    })
}

/// What the record of an input's root keeps for it (`[choices.<input>]`); `None` when the input
/// is not remembered, its root has no value or no record, or the record does not read (the plan
/// says so when it rewrites it).
pub fn remembered(
    sources: &InputSources,
    generator: &Generator,
    before: &Values,
    name: &str,
) -> Option<Choice> {
    let (_, input) = generator.inputs.iter().find(|(input, _)| input == name)?;
    if input.remember == Remember::No {
        return None;
    }
    let model = before.model(generator.root_input_of(name)?)?;
    let record = sources
        .records
        .read(text_in(model, "feature"), text_in(model, "name"))
        .ok()??;
    record.choices.get(name).cloned()
}

/// A remembered plain input's value from the record, which stands in for its default.
pub fn remembered_value(
    sources: &InputSources,
    generator: &Generator,
    before: &Values,
    name: &str,
    input: &Input,
) -> Option<String> {
    if input.is_picks() {
        return None;
    }
    remembered(sources, generator, before, name)?.value
}

/// An item's state: made when its file is there, else left out when remembered so, else new.
fn state_of(
    sources: &InputSources,
    before: &Values,
    item: &Datum,
    made: Option<&str>,
    left_out: &[String],
) -> Result<PickState, InputStop> {
    if let Some(template) = made {
        let with_item = before.with_item(item.clone());
        let path = fill(template, &with_item.pairs())
            .map_err(|why| InputStop::Template(format!("made: {why}")))?;
        if sources.view.exists(Path::new(&path)) {
            return Ok(PickState::Made);
        }
    }
    let name = name_of(item);
    match left_out.iter().any(|left| left == name) {
        true => Ok(PickState::LeftOut),
        false => Ok(PickState::New),
    }
}

/// The items of a list part of the model; none when the part is not a list.
fn list_in(model: &Datum, part: &str) -> Vec<Datum> {
    match model {
        Datum::Record(parts) => match parts.get(part) {
            Some(Datum::List(items)) => items.clone(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// Whether an item's flag of this name is set; never when there is no flag to test.
fn flag_set(item: &Datum, flag: Option<&str>) -> bool {
    let Some(flag) = flag else {
        return false;
    };
    match item {
        Datum::Record(parts) => matches!(parts.get(flag), Some(Datum::Flag(true))),
        _ => false,
    }
}

/// A text part of the model; empty when it has none.
fn text_in<'d>(model: &'d Datum, part: &str) -> &'d str {
    match model {
        Datum::Record(parts) => match parts.get(part) {
            Some(Datum::Text(text)) => text,
            _ => "",
        },
        _ => "",
    }
}
