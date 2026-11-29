//! The form an editor draws for a generator: each input's control (chosen from its type, never
//! set by the pack), its label and help, its choices, its value now and the sentence the plan
//! would stop with for it. Nothing is written and nothing stops: a half-filled form is described
//! as it stands, every input in order.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;
use sorcerer_core::domain::name_forms::apply_filter;
use sorcerer_core::ports::view::CodebaseView;

use crate::domain::generator::{Generator, Input, InputKind, ItemPartHints, NewValues, Suggestion};
use crate::domain::inputs::{Given, InputStop, Values, input_stop_text};
use crate::domain::list_items::{ItemPart, ListItem};
use crate::usecases::choices_for::{
    enum_choices, query_choice_holding_here, query_values, resolve_one, targets_exist,
};

/// A generator's form, as `spellbook.form` replies and `spellbook show --form` prints it.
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
    /// The sentence the plan would stop with for this input, or none.
    pub problem: Option<String>,
}

/// The control an input is drawn with, from its type: `text` for an ident or a text, `menu` for
/// an enum, `rows` for a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "control", rename_all = "lowercase")]
pub enum Control {
    Text,
    /// `new` is whether the value is one the project does not have yet (`allow_new`), which the
    /// plan creates.
    Menu {
        choices: Vec<String>,
        allow_new: bool,
        new: bool,
    },
    /// One row per item, each part its own control; `flag` is the per-item toggle (`?` written
    /// after an item), and the items are the value read so far.
    Rows {
        parts: Vec<FormPart>,
        flag: &'static str,
        items: Vec<FormItem>,
    },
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
    pub required: bool,
}

/// A part's control: a menu of a lookup table's keys (`keys_of`), or text with suggestions
/// offered (never enforced).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "control", rename_all = "lowercase")]
pub enum PartControl {
    Text {
        #[serde(skip_serializing_if = "Vec::is_empty")]
        suggest: Vec<String>,
    },
    Menu {
        choices: Vec<String>,
    },
}

/// One item of a list as read: each part's text by name (a part left out is empty), and whether
/// it was marked `?`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FormItem {
    pub parts: BTreeMap<String, String>,
    pub optional: bool,
}

/// What the item flag of every list is called: the `?` after an item.
const ITEM_FLAG: &str = "optional";

/// Describes a generator's form for the inputs given so far, in the generator's order. Each input
/// is described over the inputs before it as the plan would resolve them, but a problem does not
/// stop the walk: the input keeps the text it was given (or none) and the next input is
/// described after it. `here` is the editor's current file, relative to the root: an enum from a
/// query with no default takes the choice whose match holds it.
///
/// Example: with `model = task` given and `plural`'s default `{= model|plural =}`, `plural` is
/// `tasks`; with `fields = "title:text,name:te"`, `fields` has the item `title` and the problem
/// `` `fields`: `name:te`: `te` is not a kind (…) ``.
pub fn describe_form(
    view: &dyn CodebaseView,
    generator: &Generator,
    given: &Given,
    here: Option<&Path>,
) -> FormDescription {
    let walked = generator.inputs.iter().fold(
        (Values::default(), Vec::new()),
        |(before, mut inputs), (name, input)| {
            let form = FormContext {
                view,
                generator,
                before: &before,
            };
            let described = form.described(given, here, name, input);
            let after = described.values_after(before.clone(), name);
            inputs.push(described.input);
            (after, inputs)
        },
    );
    FormDescription { inputs: walked.1 }
}

/// What one input is described over: the project, the generator and the inputs before it.
struct FormContext<'a> {
    view: &'a dyn CodebaseView,
    generator: &'a Generator,
    before: &'a Values,
}

/// One input described, with its list items (for the inputs after it).
struct Described {
    input: FormInput,
    items: Option<Vec<ListItem>>,
}

impl Described {
    /// The values the next input is described over: these, this input's value and its items.
    fn values_after(&self, before: Values, name: &str) -> Values {
        let values = before.with_input(name, &self.input.value);
        match &self.items {
            Some(items) => values.with_list(name, items.clone()),
            None => values,
        }
    }
}

impl FormContext<'_> {
    /// One input: (1) its choices now; (2) the value the plan would take, with `here` standing in
    /// for an enum's missing default; (3) for a list, its items read so far and their targets
    /// checked; (4) its control from its type; (5) the first problem met on the way.
    fn described(
        &self,
        given: &Given,
        here: Option<&Path>,
        name: &str,
        input: &Input,
    ) -> Described {
        let choices = enum_choices(self.view, self.generator, self.before, name, input);
        let given = self.with_choice_holding(given, here, name, input);
        let resolved = resolve_one(self.view, self.generator, &given, self.before, name, input);
        let value = match &resolved {
            Ok(value) => value.clone(),
            Err(_) => given.get(name).unwrap_or_default().to_string(),
        };
        let listed = self.list_read(name, input, &value);
        let choices_now = choices.as_ref().map(Vec::as_slice).unwrap_or_default();
        let problem = [
            choices.as_ref().err(),
            resolved.as_ref().err(),
            listed.problem.as_ref(),
        ]
        .into_iter()
        .flatten()
        .next()
        .map(|stop| problem_text(input, stop));
        Described {
            input: FormInput {
                name: name.to_string(),
                label: input.label_text().to_string(),
                help: input.help_text().to_string(),
                control: self.control_of(input, choices_now, &value, &listed.items),
                value,
                default_uses: input.default_uses(),
                optional: input.optional,
                problem,
            },
            items: listed.items,
        }
    }

    /// The inputs given, and for an enum from a query that has no default and was not given,
    /// the choice whose match holds the editor's current file (the feature under the cursor).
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
        match query_choice_holding_here(self.view, self.generator, self.before, one_of, here) {
            Ok(Some(choice)) => {
                let mut with_choice = given.0.clone();
                with_choice.insert(name.to_string(), choice);
                Given(with_choice)
            }
            _ => given.clone(),
        }
    }

    /// A list input's items read up to the first that does not follow its pattern, then the
    /// targets its parts must name checked; nothing for another kind.
    fn list_read(&self, name: &str, input: &Input, value: &str) -> ListRead {
        let InputKind::List {
            pattern, keys_of, ..
        } = &input.kind
        else {
            return ListRead::default();
        };
        let read = pattern.items_read_so_far(value, keys_of, &self.generator.tables);
        let problem = read
            .problem
            .map(|problem| InputStop::BadItem {
                input: name.into(),
                item: problem.item,
                why: problem.why,
            })
            .or_else(|| {
                targets_exist(
                    self.view,
                    self.generator,
                    self.before,
                    name,
                    input,
                    &read.items,
                )
                .err()
            });
        ListRead {
            items: Some(read.items),
            problem,
        }
    }

    /// The control an input's type gives it.
    fn control_of(
        &self,
        input: &Input,
        choices: &[String],
        value: &str,
        items: &Option<Vec<ListItem>>,
    ) -> Control {
        match &input.kind {
            InputKind::Ident | InputKind::Text => Control::Text,
            InputKind::Enum { allow_new, .. } => Control::Menu {
                choices: choices.to_vec(),
                allow_new: *allow_new == NewValues::Allowed,
                new: *allow_new == NewValues::Allowed && input.is_new(value, choices),
            },
            InputKind::Fixed { choices } => Control::Menu {
                choices: choices.clone(),
                allow_new: false,
                new: false,
            },
            InputKind::List {
                pattern,
                keys_of,
                parts,
            } => Control::Rows {
                parts: pattern
                    .parts
                    .iter()
                    .map(|part| self.part_of(part, keys_of, parts.get(&part.name)))
                    .collect(),
                flag: ITEM_FLAG,
                items: items.iter().flatten().map(form_item).collect(),
            },
        }
    }

    /// One part's column: a menu when `keys_of` ties it to a table, else text with the part's
    /// suggestions (a `query:<name>` gives the values that query finds now).
    fn part_of(
        &self,
        part: &ItemPart,
        keys_of: &BTreeMap<String, String>,
        hints: Option<&ItemPartHints>,
    ) -> FormPart {
        let table_keys = keys_of
            .get(&part.name)
            .and_then(|table| self.generator.tables.rows(table))
            .map(|rows| rows.keys().cloned().collect::<Vec<_>>());
        let control = match table_keys {
            Some(choices) => PartControl::Menu { choices },
            None => PartControl::Text {
                suggest: self.suggestions(hints),
            },
        };
        FormPart {
            label: hints
                .and_then(|hints| hints.label.clone())
                .unwrap_or_else(|| sentence_case(&part.name)),
            help: hints.and_then(|hints| hints.help.clone()),
            name: part.name.clone(),
            control,
            required: part.required,
        }
    }

    /// A part's suggestions in order, each word once; a query that cannot be read adds nothing.
    fn suggestions(&self, hints: Option<&ItemPartHints>) -> Vec<String> {
        let words = hints
            .into_iter()
            .flat_map(|hints| &hints.suggest)
            .flat_map(|suggestion| match suggestion {
                Suggestion::Word(word) => vec![word.clone()],
                Suggestion::Query(query) => {
                    query_values(self.view, self.generator, self.before, query).unwrap_or_default()
                }
            });
        words.fold(Vec::new(), |mut kept, word| {
            if !kept.contains(&word) {
                kept.push(word);
            }
            kept
        })
    }
}

/// A list's items read so far and the first problem met, or nothing for another kind of input.
#[derive(Default)]
struct ListRead {
    items: Option<Vec<ListItem>>,
    problem: Option<InputStop>,
}

fn form_item(item: &ListItem) -> FormItem {
    FormItem {
        parts: item.parts.iter().cloned().collect(),
        optional: item.optional,
    }
}

/// A part's name as a label: `due_on` is `Due on`.
fn sentence_case(name: &str) -> String {
    apply_filter("sentence", name).unwrap_or_else(|_| name.to_string())
}

/// The sentence a form shows as an input's problem. An empty required input is `Feature is
/// missing` (its label), not the help sentence the plan asks with; any other stop is its usual
/// sentence.
fn problem_text(input: &Input, stop: &InputStop) -> String {
    match stop {
        InputStop::Missing { .. } => format!("{} is missing", input.label_text()),
        other => input_stop_text(other),
    }
}
