//! Tick boxes over a list in a root's model (a `picks` input): which items are offered, in what
//! state, which are ticked when nobody says, and what a given value ticks.
//!
//! An item is offered unless it is made already (its `made` file exists). An offered item is
//! `new`, or `left out` when the record remembers it was left unticked before. Nobody giving a
//! value ticks every new item; a left-out one stays unticked until someone ticks it.
//!
//! Example: over Workout's methods `add_entry`, `log_set` and `edit`, with `edit` never offered
//! (`unless = "edit"`), `add_entry` left out before and `log_set` made, the offer is `add_entry`
//! (left out) and `log_set` (made), and the value nobody gives is empty.

use sorcerer_core::domain::template_blocks::Datum;

use crate::domain::generator::same_name;
use crate::domain::inputs::InputStop;

/// What the person sees of one item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickState {
    /// Neither made nor left out: ticked when nobody says otherwise.
    New,
    /// Left unticked before (the record's `[choices.<input>] left_out`): offered unticked.
    LeftOut,
    /// Its file is there: shown, never offered.
    Made,
}

impl PickState {
    /// The word the form's reply carries: `new`, `left out` or `made`.
    pub fn word(self) -> &'static str {
        match self {
            PickState::New => "new",
            PickState::LeftOut => "left out",
            PickState::Made => "made",
        }
    }
}

/// One item of the model's list, with its label and state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferedItem {
    pub name: String,
    /// The name, and its parameters' names when it has any: `log_set(entry, reps, weight)`.
    pub label: String,
    pub state: PickState,
    /// The item's record in the model, what a template reads.
    pub datum: Datum,
}

impl OfferedItem {
    /// An item of the model in a state: its name and label read from its record.
    pub fn of(datum: Datum, state: PickState) -> OfferedItem {
        OfferedItem {
            name: name_of(&datum).to_string(),
            label: label_of(&datum),
            state,
            datum,
        }
    }
}

/// Every item of a picks input in the model's order: the offered ones and the made ones.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PickOffer {
    pub input: String,
    pub items: Vec<OfferedItem>,
}

/// What a picks input's value ticks: the items' records, in the model's order, and the names of
/// the offered items it leaves unticked (what the record remembers).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Picked {
    pub ticked: Vec<Datum>,
    pub left_out: Vec<String>,
}

impl PickOffer {
    /// The value when nobody gives one: every new item, comma-joined.
    ///
    /// Example: `add_entry` new and `log_set` left out give `add_entry`.
    pub fn default_value(&self) -> String {
        self.items
            .iter()
            .filter(|item| item.state == PickState::New)
            .map(|item| item.name.as_str())
            .collect::<Vec<_>>()
            .join(",")
    }

    /// What a value ticks: a comma list of offered names (any case form, spaces ignored). A
    /// name that is not offered (unknown, made, or never offered) stops, naming the offered
    /// items.
    ///
    /// Example: with `add_entry` and `log_set` offered, `"log_set"` ticks `log_set` and leaves
    /// `add_entry` out; `"rename"` stops with `methods: "rename" is not one of: add_entry,
    /// log_set`.
    pub fn picked(&self, value: &str) -> Result<Picked, InputStop> {
        let offered: Vec<&OfferedItem> = self
            .items
            .iter()
            .filter(|item| item.state != PickState::Made)
            .collect();
        let names: Vec<&str> = value
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .collect();
        if let Some(made) = names.iter().find(|name| {
            self.items
                .iter()
                .any(|item| item.state == PickState::Made && same_name(&item.name, name))
        }) {
            return Err(InputStop::Template(made_already_text(&self.input, made)));
        }
        if let Some(unknown) = names
            .iter()
            .find(|name| !offered.iter().any(|item| same_name(&item.name, name)))
        {
            return Err(InputStop::NotAChoice {
                input: self.input.clone(),
                given: (*unknown).to_string(),
                choices: offered.iter().map(|item| item.name.clone()).collect(),
            });
        }
        let is_ticked = |item: &&OfferedItem| names.iter().any(|name| same_name(&item.name, name));
        let (ticked, unticked): (Vec<&OfferedItem>, Vec<&OfferedItem>) =
            offered.into_iter().partition(is_ticked);
        Ok(Picked {
            ticked: ticked.iter().map(|item| item.datum.clone()).collect(),
            left_out: unticked.iter().map(|item| item.name.clone()).collect(),
        })
    }
}

/// A picks input's tick boxes as the form shows them, in the model's order: each item's name,
/// and whether it is made (shown, and never ticked).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TickBoxes(pub Vec<TickBox>);

/// One tick box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TickBox {
    pub name: String,
    pub made: Made,
}

/// Whether an item's file is there already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Made {
    Yes,
    No,
}

/// Why a box cannot be ticked or unticked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TickStop {
    /// The box is past the last one (`boxes` is how many there are).
    NoSuchBox { index: usize, boxes: usize },
    /// The item is made: its box is not a choice.
    Made { name: String },
}

impl TickBoxes {
    /// The value after the box at `index` (counted from 0) is ticked or unticked: the names
    /// `value` ticks (any case form), with this one in or out, comma-joined in the boxes' order.
    /// A name in `value` that no box has is dropped. Unticking the last box gives `""`.
    ///
    /// Example: with the boxes `add_entry` and `log_set` and the value `log_set`, ticking box 0
    /// gives `add_entry,log_set`; unticking box 1 instead gives `""`.
    pub fn ticked(&self, value: &str, index: usize, on: bool) -> Result<String, TickStop> {
        let chosen = self.0.get(index).ok_or(TickStop::NoSuchBox {
            index,
            boxes: self.0.len(),
        })?;
        if chosen.made == Made::Yes {
            return Err(TickStop::Made {
                name: chosen.name.clone(),
            });
        }
        let in_value = |name: &str| {
            value
                .split(',')
                .any(|ticked| same_name(ticked.trim(), name))
        };
        let names: Vec<&str> = self
            .0
            .iter()
            .enumerate()
            .filter(|(at, item)| match *at == index {
                true => on,
                false => item.made == Made::No && in_value(&item.name),
            })
            .map(|(_, item)| item.name.as_str())
            .collect();
        Ok(names.join(","))
    }
}

/// The sentence a tick is refused with, for tick boxes labelled `label`; boxes are counted from
/// 1 in it.
///
/// Example: `Methods has no box 3: it has 2.`; `"log_set" is made already, so it cannot be
/// ticked.`
pub fn tick_stop_text(stop: &TickStop, label: &str) -> String {
    match stop {
        TickStop::NoSuchBox { index, boxes } => {
            format!(
                "{label} has no box {}: it has {boxes}.",
                index.saturating_add(1)
            )
        }
        TickStop::Made { name } => format!("\"{name}\" is made already, so it cannot be ticked."),
    }
}

/// `methods: "log_set" is made already`.
fn made_already_text(input: &str, name: &str) -> String {
    format!("{input}: \"{name}\" is made already")
}

/// An item's `name` part; empty when it has none (the load checks refuse such a list).
pub fn name_of(datum: &Datum) -> &str {
    match datum {
        Datum::Record(parts) => match parts.get("name") {
            Some(Datum::Text(name)) => name,
            _ => "",
        },
        _ => "",
    }
}

/// `log_set(entry, reps, weight)` for an item with a `params` list; the bare name otherwise.
fn label_of(datum: &Datum) -> String {
    let name = name_of(datum);
    match datum {
        Datum::Record(parts) => match parts.get("params") {
            Some(Datum::List(params)) => {
                let names: Vec<&str> = params.iter().map(name_of).collect();
                format!("{name}({})", names.join(", "))
            }
            _ => name.to_string(),
        },
        _ => name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxes() -> TickBoxes {
        let tick_box = |name: &str, made| TickBox {
            name: name.to_string(),
            made,
        };
        TickBoxes(vec![
            tick_box("add_entry", Made::No),
            tick_box("log_set", Made::No),
            tick_box("rename", Made::Yes),
        ])
    }

    #[test]
    fn a_tick_writes_the_ticked_names_in_the_boxes_order() {
        assert_eq!(
            boxes().ticked("Log_Set", 0, true),
            Ok("add_entry,log_set".to_string())
        );
        assert_eq!(boxes().ticked("log_set,gone", 1, false), Ok(String::new()));
        assert_eq!(
            boxes().ticked("", 1, true),
            Ok("log_set".to_string()),
            "a made name is never in the value"
        );
    }

    #[test]
    fn a_made_box_or_one_past_the_end_is_refused() {
        assert_eq!(
            boxes().ticked("", 2, true),
            Err(TickStop::Made {
                name: "rename".into()
            })
        );
        assert_eq!(
            boxes().ticked("", 3, true),
            Err(TickStop::NoSuchBox { index: 3, boxes: 3 })
        );
        let past_any_end = boxes().ticked("", usize::MAX, true).unwrap_err();
        assert_eq!(
            tick_stop_text(&past_any_end, "Methods"),
            format!("Methods has no box {}: it has 3.", usize::MAX)
        );
    }
}
