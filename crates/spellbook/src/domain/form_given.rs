//! What a person has edited in a generator's form, as the editor keeps it between requests.
//! The server keeps nothing between requests: each `spellbook.formEdit` reply carries this
//! `given`, and the editor sends it back, unread, with the next edit.
//!
//! On the wire it is `{ "version": 1, "values": { "model": "task", "plural": "" } }`: each input
//! the person edited, as text (a list's comma text, a tables input's `address=value` pairs), and
//! `""` for one they emptied. An input that is not there was never edited, so its default keeps
//! following the inputs it reads.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::generator::Generator;
use super::inputs::Given;

/// The version of the `given` this spellbook writes and reads. A `given` written by another
/// version is refused, and the form is opened again.
pub const FORM_GIVEN_VERSION: u64 = 1;

/// The inputs a person edited in a form, by name, as text; `""` means emptied.
///
/// Example: after typing `task` into `model` and clearing `plural`, the values are
/// `{ "model": "task", "plural": "" }`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FormGiven {
    values: BTreeMap<String, String>,
}

/// Why a `given` an editor sent cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormGivenStop {
    /// Written by a spellbook whose `given` has another version: the person opens the form again.
    AnotherVersion,
    /// Not a `given` at all: a malformed command, with what is wrong.
    Malformed(String),
}

impl FormGiven {
    /// The inputs given in a plain name-to-text map (`spellbook.form`'s `inputs`), each one as
    /// edited. A name the generator does not declare is left out: a built-in (`project`,
    /// `timestamp`) is the plan's to set, and any other name is no input of the form.
    ///
    /// Example: for `shape`, `{ "model": "task", "project": "other" }` keeps only `model`.
    pub fn from_given(given: &Given, generator: &Generator) -> FormGiven {
        FormGiven {
            values: given.0.clone(),
        }
        .declared_by(generator)
    }

    /// Only the inputs the generator declares. A `given` sent back is read whole, so a client
    /// that does not echo it faithfully could add a built-in; held to the declared inputs, a
    /// `timestamp` in it is not frozen into what is sent to the plan.
    ///
    /// Example: for `stamped`, `{ "timestamp": "1", "path": "x" }` keeps only `path`.
    pub fn declared_by(self, generator: &Generator) -> FormGiven {
        FormGiven {
            values: self
                .values
                .into_iter()
                .filter(|(name, _)| generator.has_input(name))
                .collect(),
        }
    }

    /// Reads a `given` as an editor sent it back. An empty object is the form before any edit,
    /// which a client may send before it has had a reply; an empty list is the same (an empty
    /// Lua table arrives as one), and so are `values` that are an empty list.
    ///
    /// Example: `{ "version": 1, "values": { "model": "task" } }` gives `model = task`;
    /// `{ "version": 2, "values": {} }` is [`FormGivenStop::AnotherVersion`]; `"task"` is
    /// [`FormGivenStop::Malformed`].
    pub fn read(json: &Value) -> Result<FormGiven, FormGivenStop> {
        if is_an_empty_list(json) {
            return Ok(FormGiven::default());
        }
        let Some(object) = json.as_object() else {
            return Err(malformed("the given should be an object"));
        };
        if object.is_empty() {
            return Ok(FormGiven::default());
        }
        if object.get("version").and_then(Value::as_u64) != Some(FORM_GIVEN_VERSION) {
            return Err(FormGivenStop::AnotherVersion);
        }
        let values = match object.get("values") {
            Some(values) if is_an_empty_list(values) => return Ok(FormGiven::default()),
            values => values
                .and_then(Value::as_object)
                .ok_or_else(|| malformed("the given's values should be an object"))?,
        };
        values
            .iter()
            .map(|(name, text)| match text.as_str() {
                Some(text) => Ok((name.clone(), text.to_string())),
                None => Err(malformed(format!(
                    "the given value of {name} should be text"
                ))),
            })
            .collect::<Result<_, _>>()
            .map(|values| FormGiven { values })
    }

    /// The `given` as the reply carries it.
    pub fn json(&self) -> Value {
        json!({ "version": FORM_GIVEN_VERSION, "values": self.values })
    }

    /// These edits and one more: the input set to this text (`""` empties it).
    pub fn with_value(self, input: &str, text: &str) -> FormGiven {
        let mut values = self.values;
        values.insert(input.to_string(), text.to_string());
        FormGiven { values }
    }

    /// The edits as the inputs given to the form and the plan.
    pub fn given(&self) -> Given {
        Given(self.values.clone())
    }

    /// The text the person gave this input, when they edited it.
    pub fn value(&self, input: &str) -> Option<&str> {
        self.values.get(input).map(String::as_str)
    }

    /// Whether the person edited this input (to empty or to some text).
    pub fn is_edited(&self, input: &str) -> bool {
        self.values.contains_key(input)
    }

    /// The inputs the person emptied, in name order.
    pub fn emptied(&self) -> impl Iterator<Item = &str> {
        self.values
            .iter()
            .filter(|(_, text)| text.is_empty())
            .map(|(name, _)| name.as_str())
    }
}

/// Whether the JSON is `[]`: what an empty Lua table becomes, so it stands for `{}`.
fn is_an_empty_list(json: &Value) -> bool {
    json.as_array().is_some_and(Vec::is_empty)
}

fn malformed(why: impl Into<String>) -> FormGivenStop {
    FormGivenStop::Malformed(why.into())
}

/// The sentence a `given` of another version is refused with.
pub fn another_version_text() -> String {
    "This form was drawn by another spellbook: open the generator again.".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_given_reads_back_what_it_wrote() {
        let given = FormGiven::default()
            .with_value("model", "task")
            .with_value("plural", "");
        assert_eq!(
            given.json(),
            json!({ "version": 1, "values": { "model": "task", "plural": "" } })
        );
        assert_eq!(FormGiven::read(&given.json()), Ok(given));
    }

    #[test]
    fn an_empty_object_is_the_form_before_any_edit() {
        assert_eq!(FormGiven::read(&json!({})), Ok(FormGiven::default()));
    }

    #[test]
    fn an_empty_list_is_an_empty_object_as_a_lua_client_sends_it() {
        assert_eq!(FormGiven::read(&json!([])), Ok(FormGiven::default()));
        assert_eq!(
            FormGiven::read(&json!({ "version": 1, "values": [] })),
            Ok(FormGiven::default())
        );
        assert!(matches!(
            FormGiven::read(&json!(["model"])),
            Err(FormGivenStop::Malformed(_))
        ));
    }

    #[test]
    fn another_version_or_a_malformed_given_is_refused() {
        assert_eq!(
            FormGiven::read(&json!({ "version": 2, "values": {} })),
            Err(FormGivenStop::AnotherVersion)
        );
        assert_eq!(
            FormGiven::read(&json!({ "values": {} })),
            Err(FormGivenStop::AnotherVersion)
        );
        assert!(matches!(
            FormGiven::read(&json!({ "version": 1, "values": { "model": 3 } })),
            Err(FormGivenStop::Malformed(_))
        ));
        assert!(matches!(
            FormGiven::read(&json!("model=task")),
            Err(FormGivenStop::Malformed(_))
        ));
    }

    #[test]
    fn a_later_value_replaces_an_earlier_one() {
        let given = FormGiven::default()
            .with_value("model", "task")
            .with_value("model", "order");
        assert_eq!(given.given().get("model"), Some("order"));
    }

    #[test]
    fn emptied_names_only_the_inputs_cleared() {
        let given = FormGiven::default()
            .with_value("model", "task")
            .with_value("plural", "")
            .with_value("feature", "");
        assert_eq!(given.emptied().collect::<Vec<_>>(), ["feature", "plural"]);
        assert!(given.is_edited("plural"));
        assert!(!given.is_edited("style"));
    }
}
