//! The form an editor draws for a generator: each input's control (chosen from its type, never
//! set by the pack), its label and help, its choices, its value now and the sentence the plan
//! would stop with for it. Nothing is written and nothing stops: a half-filled form is described
//! as it stands, every input in order.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;
use sorcerer_core::domain::template_blocks::Datum;

use crate::domain::aggregate_text::{problem_lines, read_back_text};
use crate::domain::generator::{
    Asked, Generator, Input, InputKind, ItemPartHints, NewValues, Suggestion,
};
use crate::domain::inputs::{Given, InputStop, Values, input_stop_text};
use crate::domain::list_items::{
    AppliesWhen, Choice, FlagSpelling, ItemFlag, ItemPart, ItemPattern, PartKeys, ReadItem,
    ReadItems,
};
use crate::domain::picks::PickOffer;
use crate::usecases::choices_for::{
    InputSources, aggregates_for, enum_choices, query_choice_holding_here, query_values,
    resolve_one, root_choices, root_model, root_named, targets_exist,
};
use crate::usecases::pick_offer::{pick_offer, remembered_value};
use crate::usecases::propose_tables::{TablesAsked, aggregate_of, propose_tables, record_seen};
use crate::usecases::tables_form::{FormRecord, TablesShown, form_record, form_tables};

/// A generator's form, as `spellbook show --form` prints it; `spellbook.form` and
/// `spellbook.formEdit` reply with its inputs beside `given` and `plan_inputs` (`edit_form.rs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FormDescription {
    pub inputs: Vec<FormInput>,
}

/// One input of the form.
///
/// Example (JSON): `{ "name": "plural", "label": "Plural", "help": "The table's name",
/// "control": "text", "value": "tasks", "default_uses": ["model"], "optional": false,
/// "problem": null }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FormInput {
    pub name: String,
    /// The input's `label`, else its `prompt`.
    pub label: String,
    /// The input's `help`, else its `prompt`.
    pub help: String,
    #[serde(flatten)]
    pub control: Control,
    /// The value given, else what the plan would take (the filled default, the only choice, the
    /// choice holding the editor's current file), else empty.
    pub value: String,
    /// The inputs the default reads: when one of them changes, an input the person has not
    /// edited gets a new value.
    pub default_uses: Vec<String>,
    pub optional: bool,
    /// The sentence the plan would stop with for this input, or none. For a list it is the first
    /// item's problem.
    pub problem: Option<String>,
    /// For a root input with a value: what was read in its aggregate, as `spellbook model`
    /// prints it. Left out of the JSON for other inputs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read: Option<ModelRead>,
    /// For a root input whose value names no aggregate: why, as one sentence. Left out of the
    /// JSON otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_read: Option<String>,
    /// A word on where the value came from: `from the record` when a remembered input takes
    /// the value its root's record keeps. Left out of the JSON otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// The note on a value a remembered input takes from its root's record.
pub const FROM_THE_RECORD: &str = "from the record";

/// What was read in a root input's aggregate: the read-back screen's lines and its problems,
/// each one line.
///
/// Example (JSON): `{ "lines": ["Root        Workout …", "  fields    performed_on: …"],
/// "problems": [] }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelRead {
    pub lines: Vec<String>,
    pub problems: Vec<String>,
}

/// The control an input is drawn with, from its type: `text` for an ident or a text, `menu` for
/// an enum, `rows` for a list, `tables` for a tables input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "control", rename_all = "lowercase")]
pub enum Control {
    Text,
    /// `new` is whether the value is one the project does not have yet (`allow_new`), which the
    /// plan creates.
    Menu {
        choices: Vec<Choice>,
        allow_new: bool,
        new: bool,
    },
    /// One row per item, each part its own column, then each flag a checkbox column (the
    /// declared ones, then `optional`). `format` is how to write the value as comma text, for
    /// a typist; the window does not show it. The items are the value read, each with its
    /// problem.
    Rows {
        parts: Vec<FormPart>,
        flags: Vec<FormFlag>,
        format: String,
        items: Vec<FormItem>,
    },
    /// The tables laid out for the input's root, as rows with their statuses, and the record
    /// they were seeded from (see [`TablesShown`]).
    Tables(TablesShown),
    /// Tick boxes over a list of the root's model: every item in the model's order with its
    /// state. A `made` item is shown and is not a choice; the value is a comma list of the
    /// ticked names.
    Picks {
        items: Vec<FormPick>,
    },
}

/// One tick box: the item's name, its label, and `new`, `left out` or `made`.
///
/// Example (JSON): `{ "name": "log_set", "label": "log_set(entry, reps, weight)", "state":
/// "new" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FormPick {
    pub name: String,
    pub label: String,
    pub state: String,
}

/// One part of a list's item, as a column of the row editor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FormPart {
    pub name: String,
    /// The part's `label`, else its name in sentence case (`due_on` is `Due on`).
    pub label: String,
    pub help: Option<String>,
    #[serde(flatten)]
    pub control: PartControl,
    /// Whether an item the part applies to must fill it: the pattern requires it, or it has an
    /// `applies_when`.
    pub required: bool,
    /// The items the cell is shown for (`{ "kind": ["ref"] }`); left out when it is every item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub applies_when: Option<BTreeMap<String, Vec<String>>>,
}

/// One flag of a list's item, as a checkbox column of the row editor. `word` is how a set flag
/// is written after the parts in the comma text (`:unique`); the built-in `optional` has none
/// (it is the `?` at the end).
///
/// Example (JSON): `{ "name": "unique", "word": "unique", "label": "Unique", "help": "No two
/// rows …", "applies_when": { "kind": ["text", "int"] } }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FormFlag {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub word: Option<String>,
    pub label: String,
    pub help: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub applies_when: Option<BTreeMap<String, Vec<String>>>,
}

/// A part's control: a menu of a lookup table's keys (`keys_of`), or text with suggestions
/// offered (never enforced).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "control", rename_all = "lowercase")]
pub enum PartControl {
    /// `suggest` holds the values offered, in the same shape as a menu's choices
    /// (`[{ "value": "projects" }]`), so an editor can pick from them and still take other text.
    Text {
        #[serde(skip_serializing_if = "Vec::is_empty")]
        suggest: Vec<Choice>,
    },
    Menu {
        choices: Vec<Choice>,
    },
}

/// One item of a list as read: each part's text by name (a part left out is empty), each flag
/// by name, and the first thing wrong with the item.
///
/// Example (JSON): `{ "parts": { "name": "owner", "kind": "ref", "target": "" },
/// "flags": { "unique": false, "optional": false },
/// "problem": "Choose what \"owner\" points to." }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FormItem {
    pub parts: BTreeMap<String, String>,
    pub flags: BTreeMap<String, bool>,
    pub problem: Option<String>,
}

impl FormItem {
    /// A blank row, added and not yet filled: every part empty, no flag set, no problem.
    pub fn blank(pattern: &ItemPattern) -> FormItem {
        let item = pattern.item("");
        FormItem {
            parts: item.parts.into_iter().collect(),
            flags: item.flags.into_iter().collect(),
            problem: None,
        }
    }
}

/// Describes a generator's form for the inputs given so far, in the generator's order. Each input
/// is described over the inputs before it as the plan would resolve them, but a problem does not
/// stop the walk: the input keeps the text it was given (or none) and the next input is
/// described after it. `here` is the editor's current file, relative to the root: an enum from a
/// query with no default takes the choice whose match holds it. An input `asked_when` leaves
/// out is not in the form, and is empty for the inputs after it.
///
/// Example: with `model = task` given and `plural`'s default `{= model|plural =}`, `plural` is
/// `tasks`; with `fields = "title:text,name:te"`, `fields` has the items `title` and `name`,
/// the second with the problem `"te" is not a kind: choose int, ref or text.`, which is also
/// the input's problem.
pub fn describe_form(
    sources: &InputSources,
    generator: &Generator,
    given: &Given,
    here: Option<&Path>,
) -> FormDescription {
    let (_, inputs) = generator.inputs.iter().fold(
        (Values::default(), Vec::new()),
        |(before, mut inputs), (name, input)| {
            if input.asked_when.asked(&before.pairs()) == Asked::No {
                return (before.with_unasked(name), inputs);
            }
            let form = FormContext {
                sources,
                generator,
                before: &before,
            };
            let described = form.described(given, here, name, input);
            let after = described.values_after(before.clone(), name);
            inputs.push(described.input);
            (after, inputs)
        },
    );
    FormDescription { inputs }
}

/// What one input is described over: the project, the generator and the inputs before it.
struct FormContext<'a> {
    sources: &'a InputSources<'a>,
    generator: &'a Generator,
    before: &'a Values,
}

/// One input described, with its list items and its root's model (for the inputs after it).
struct Described {
    input: FormInput,
    read: Option<ReadItems>,
    model: Option<Datum>,
}

impl Described {
    /// The values the next input is described over: these, this input's model when it is a
    /// root, its value and its items.
    fn values_after(&self, before: Values, name: &str) -> Values {
        let before = match &self.model {
            Some(model) => before.with_model(name, model.clone()),
            None => before,
        };
        let values = before.with_input(name, &self.input.value);
        match &self.read {
            Some(read) => values.with_list(name, read.items()),
            None => values,
        }
    }
}

impl FormContext<'_> {
    /// One input: (1) its choices now; (2) the value the plan would take, with `here` standing in
    /// for an enum's missing default; (3) for a list, its items read, each with its problem;
    /// for a tables input, its tables laid out; (4) its control from its type; (5) the first
    /// problem met on the way.
    fn described(
        &self,
        given: &Given,
        here: Option<&Path>,
        name: &str,
        input: &Input,
    ) -> Described {
        let choices = enum_choices(self.sources, self.generator, self.before, name, input);
        let given = self.with_choice_holding(given, here, name, input);
        let resolved = resolve_one(
            self.sources,
            self.generator,
            &given,
            self.before,
            name,
            input,
        );
        let value = match &resolved {
            Ok(value) => value.clone(),
            Err(_) => given.get(name).unwrap_or_default().to_string(),
        };
        let listed = self.list_read(name, input, &value);
        let laid = self.tables_read(name, input, &value);
        let offer = self.picks_offered(name, input);
        let choices_now = choices.as_ref().map(Vec::as_slice).unwrap_or_default();
        let problem = first_problem([
            choices.as_ref().err(),
            resolved.as_ref().err(),
            listed.problem.as_ref(),
            laid.problem.as_ref(),
            offer.as_ref().err(),
        ]);
        let note = self.note_on(&given, name, input);
        let model = self.root_model_of(name, input, &value);
        let (read, not_read) = self.model_read(name, input, &value);
        Described {
            input: FormInput {
                name: name.to_string(),
                label: input.label_text().to_string(),
                help: input.help_text().to_string(),
                control: self.control_of(
                    input,
                    choices_now,
                    &value,
                    listed.read.as_ref(),
                    laid.shown,
                    offer.ok(),
                ),
                value,
                default_uses: input.default_uses(),
                optional: input.optional,
                problem,
                read,
                not_read,
                note,
            },
            read: listed.read,
            model,
        }
    }

    /// A root input's model, when its value names an aggregate; nothing for another input.
    fn root_model_of(&self, name: &str, input: &Input, value: &str) -> Option<Datum> {
        if !input.is_root() || value.is_empty() {
            return None;
        }
        root_model(self.sources, self.generator, name, value).ok()
    }

    /// What a picks input offers now; nothing for another input.
    fn picks_offered(&self, name: &str, input: &Input) -> Result<PickOffer, InputStop> {
        match input.is_picks() {
            true => pick_offer(self.sources, self.generator, self.before, name),
            false => Ok(PickOffer::default()),
        }
    }

    /// `from the record` when the input was not given and its root's record keeps its value.
    fn note_on(&self, given: &Given, name: &str, input: &Input) -> Option<String> {
        if given.get(name).is_some() {
            return None;
        }
        remembered_value(self.sources, self.generator, self.before, name, input)
            .map(|_| FROM_THE_RECORD.to_string())
    }

    /// For a root input with a value, what was read in its aggregate, or why its value names
    /// none; nothing for another input.
    fn model_read(
        &self,
        name: &str,
        input: &Input,
        value: &str,
    ) -> (Option<ModelRead>, Option<String>) {
        if !input.is_root() || value.is_empty() {
            return (None, None);
        }
        let read = aggregates_for(self.sources, self.generator).and_then(|found| {
            root_named(found, name, value).map(|aggregate| ModelRead {
                lines: read_back_text(aggregate),
                problems: problem_lines(aggregate),
            })
        });
        match read {
            Ok(read) => (Some(read), None),
            Err(InputStop::RootNotRead { why, .. } | InputStop::AmbiguousRoot { why, .. }) => {
                (None, Some(why))
            }
            Err(stop) => (None, Some(input_stop_text(&stop))),
        }
    }

    /// The inputs given, and for an enum from a query that has no default and was not given,
    /// the choice whose match holds the editor's current file (the feature under the cursor,
    /// or the aggregate whose file it is).
    fn with_choice_holding(
        &self,
        given: &Given,
        here: Option<&Path>,
        name: &str,
        input: &Input,
    ) -> Given {
        let InputKind::Enum { one_of, .. } = &input.kind else {
            return given.clone();
        };
        let (Some(here), None, None) = (here, given.get(name), &input.default) else {
            return given.clone();
        };
        match query_choice_holding_here(self.sources, self.generator, self.before, one_of, here) {
            Ok(Some(choice)) => {
                let mut with_choice = given.0.clone();
                with_choice.insert(name.to_string(), choice);
                Given(with_choice)
            }
            _ => given.clone(),
        }
    }

    /// A list input's items, each with its problem, the targets its parts must name checked
    /// (a query that cannot be read is the input's problem, the items kept unchecked); nothing
    /// for another kind.
    fn list_read(&self, name: &str, input: &Input, value: &str) -> ListRead {
        let InputKind::List {
            pattern, keys_of, ..
        } = &input.kind
        else {
            return ListRead::default();
        };
        let keys = PartKeys {
            keys_of,
            tables: &self.generator.tables,
        };
        let read = pattern.read_items(value, keys);
        let checked = targets_exist(
            self.sources,
            self.generator,
            self.before,
            input,
            read.clone(),
        );
        let (read, stop) = match checked {
            Ok(checked) => (checked, None),
            Err(stop) => (read, Some(stop)),
        };
        let problem = stop.or_else(|| {
            read.first_problem().map(|why| InputStop::BadItem {
                input: name.into(),
                why: why.to_string(),
            })
        });
        ListRead {
            read: Some(read),
            problem,
        }
    }

    /// A tables input's tables laid out for the root its `of` names, with the record they were
    /// seeded from; a stop is the input's problem, and the tables are left out. Nothing for
    /// another input, or before the root has a value.
    fn tables_read(&self, name: &str, input: &Input, value: &str) -> TablesRead {
        let InputKind::Tables { of } = &input.kind else {
            return TablesRead::default();
        };
        let root = self.before.get(of).unwrap_or_default();
        if root.is_empty() {
            return TablesRead::default();
        }
        let asked = TablesAsked {
            input: name,
            changes: value,
            root_input: of,
            root,
        };
        let record = aggregate_of(self.sources, self.generator, &asked)
            .ok()
            .map(|aggregate| form_record(&record_seen(self.sources, aggregate)));
        match propose_tables(self.sources, self.generator, &asked) {
            Ok(proposed) => TablesRead {
                shown: TablesShown {
                    record: record.map(|record| FormRecord {
                        dropped: proposed.dropped.clone(),
                        ..record
                    }),
                    tables: Some(form_tables(&proposed.layout)),
                },
                problem: None,
            },
            Err(stop) => TablesRead {
                shown: TablesShown {
                    record,
                    tables: None,
                },
                problem: Some(stop),
            },
        }
    }

    /// The control an input's type gives it.
    fn control_of(
        &self,
        input: &Input,
        choices: &[String],
        value: &str,
        read: Option<&ReadItems>,
        tables: TablesShown,
        offer: Option<PickOffer>,
    ) -> Control {
        match &input.kind {
            InputKind::Ident | InputKind::Text => Control::Text,
            InputKind::Tables { .. } => Control::Tables(tables),
            InputKind::Picks { .. } => Control::Picks {
                items: offer.map(form_picks).unwrap_or_default(),
            },
            InputKind::Enum { .. } if input.is_root() => Control::Menu {
                choices: self.labelled_root_choices(),
                allow_new: false,
                new: false,
            },
            InputKind::Enum { allow_new, .. } => Control::Menu {
                choices: plain_choices(choices),
                allow_new: *allow_new == NewValues::Allowed,
                new: *allow_new == NewValues::Allowed && input.is_new(value, choices),
            },
            InputKind::Fixed { choices } => Control::Menu {
                choices: plain_choices(choices),
                allow_new: false,
                new: false,
            },
            InputKind::List {
                pattern,
                keys_of,
                parts,
            } => {
                let keys = PartKeys {
                    keys_of,
                    tables: &self.generator.tables,
                };
                self.rows_of(pattern, keys, parts, read)
            }
        }
    }

    /// Every aggregate as a root input's menu offers it, each labelled with its feature
    /// (`workouts · Workout`); none when the aggregates cannot be read.
    fn labelled_root_choices(&self) -> Vec<Choice> {
        root_choices(self.sources, self.generator)
            .unwrap_or_default()
            .into_iter()
            .map(|choice| Choice {
                value: choice.value,
                label: Some(choice.label),
            })
            .collect()
    }

    /// A list's row editor: a column per part, a checkbox per flag, the format line, the items.
    fn rows_of(
        &self,
        pattern: &ItemPattern,
        keys: PartKeys,
        parts: &BTreeMap<String, ItemPartHints>,
        read: Option<&ReadItems>,
    ) -> Control {
        Control::Rows {
            parts: pattern
                .parts
                .iter()
                .map(|part| self.part_of(part, keys, parts.get(&part.name)))
                .collect(),
            flags: pattern.flags.iter().map(form_flag).collect(),
            format: pattern.format_line(),
            items: read
                .iter()
                .flat_map(|read| &read.0)
                .map(form_item)
                .collect(),
        }
    }

    /// One part's column: a menu when `keys_of` ties it to a table (each choice with its row's
    /// label, the part's `except` left out), else text with the part's suggestions (a `query:<name>` gives the values that
    /// query finds now).
    fn part_of(&self, part: &ItemPart, keys: PartKeys, hints: Option<&ItemPartHints>) -> FormPart {
        let control = match keys.offered(part) {
            Some(choices) => PartControl::Menu { choices },
            None => PartControl::Text {
                suggest: self.suggestions(hints),
            },
        };
        FormPart {
            name: part.name.clone(),
            label: part.label.clone(),
            help: hints.and_then(|hints| hints.help.clone()),
            control,
            required: part.needed(),
            applies_when: applies_when_shown(&part.applies_when),
        }
    }

    /// A part's suggestions in order, each word once, as choices with no label (a word or a
    /// value a query finds says nothing more than itself); a query that cannot be read adds
    /// nothing.
    ///
    /// Example: `suggest = ["query:features"]` in a project with the features `accounts` and
    /// `projects` gives `[{ "value": "accounts" }, { "value": "projects" }]`.
    fn suggestions(&self, hints: Option<&ItemPartHints>) -> Vec<Choice> {
        let words = hints
            .into_iter()
            .flat_map(|hints| &hints.suggest)
            .flat_map(|suggestion| match suggestion {
                Suggestion::Word(word) => vec![word.clone()],
                Suggestion::Query(query) => {
                    query_values(self.sources, self.generator, self.before, query)
                        .unwrap_or_default()
                }
            });
        let words = words.fold(Vec::new(), |mut kept, word| {
            if !kept.contains(&word) {
                kept.push(word);
            }
            kept
        });
        plain_choices(&words)
    }
}

/// A tables input's control and the stop its tables met; nothing for another kind of input.
#[derive(Default)]
struct TablesRead {
    shown: TablesShown,
    problem: Option<InputStop>,
}

/// A list's items, each with its problem, and the input's first problem; nothing for another
/// kind of input.
#[derive(Default)]
struct ListRead {
    read: Option<ReadItems>,
    problem: Option<InputStop>,
}

/// Each item of an offer as a tick box.
fn form_picks(offer: PickOffer) -> Vec<FormPick> {
    offer
        .items
        .into_iter()
        .map(|item| FormPick {
            name: item.name,
            label: item.label,
            state: item.state.word().to_string(),
        })
        .collect()
}

fn form_item(read: &ReadItem) -> FormItem {
    FormItem {
        parts: read.item.parts.iter().cloned().collect(),
        flags: read.item.flags.iter().cloned().collect(),
        problem: read.problem.clone(),
    }
}

fn form_flag(flag: &ItemFlag) -> FormFlag {
    FormFlag {
        name: flag.name.clone(),
        word: match &flag.spelling {
            FlagSpelling::Word(word) => Some(word.clone()),
            FlagSpelling::QuestionMark => None,
        },
        label: flag.label.clone(),
        help: flag.help.clone(),
        applies_when: applies_when_shown(&flag.applies_when),
    }
}

/// An `applies_when` as the reply carries it: left out when it is every item.
fn applies_when_shown(applies_when: &AppliesWhen) -> Option<BTreeMap<String, Vec<String>>> {
    (!applies_when.is_always()).then(|| applies_when.0.clone())
}

/// An enum's choices, which carry no labels.
fn plain_choices(choices: &[String]) -> Vec<Choice> {
    choices.iter().map(|choice| Choice::plain(choice)).collect()
}

/// The sentence of the first stop met describing an input: its choices, then its value, then
/// its list items, its tables or its tick boxes. `None` when none stopped.
fn first_problem(stops: [Option<&InputStop>; 5]) -> Option<String> {
    stops.into_iter().flatten().next().map(input_stop_text)
}
