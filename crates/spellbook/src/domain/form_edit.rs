//! One edit a person makes in a generator's form, as `spellbook.formEdit` takes it.
//!
//! A text box or a menu set is `{ "input": "model", "text": "task" }`, where `""` empties the
//! input. Rows, flags, tick boxes and tables have edits of their own later; until then any
//! other shape is a malformed command.

use serde::Deserialize;
use serde_json::Value;

/// One edit to the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormEdit {
    /// A text box or a menu set to this text; `""` empties it.
    Text { input: String, text: String },
}

/// The wire shape of a text edit: exactly these two fields, so an edit of a later shape
/// (`{ input, row, part, text }`) is refused instead of read as a text edit.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TextEdit {
    input: String,
    text: String,
}

impl FormEdit {
    /// Reads the edit an editor sent, or says why it is not one.
    ///
    /// Example: `{ "input": "plural", "text": "" }` empties `plural`; `{ "input": "fields",
    /// "add_row": true }` is refused.
    pub fn read(json: &Value) -> Result<FormEdit, String> {
        TextEdit::deserialize(json)
            .map(|edit| FormEdit::Text {
                input: edit.input,
                text: edit.text,
            })
            .map_err(|why| format!("the edit should be {{ input, text }}: {why}"))
    }

    /// The input the edit changes.
    pub fn input(&self) -> &str {
        match self {
            FormEdit::Text { input, .. } => input,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_text_edit_is_read() {
        let edit = FormEdit::read(&json!({ "input": "plural", "text": "" })).unwrap();
        assert_eq!(
            edit,
            FormEdit::Text {
                input: "plural".into(),
                text: String::new()
            }
        );
        assert_eq!(edit.input(), "plural");
    }

    #[test]
    fn an_edit_of_another_shape_is_refused() {
        let row = json!({ "input": "fields", "row": 0, "part": "name", "text": "x" });
        assert!(FormEdit::read(&row).is_err());
        assert!(FormEdit::read(&json!({ "input": "fields" })).is_err());
        assert!(FormEdit::read(&json!("model=task")).is_err());
    }
}
