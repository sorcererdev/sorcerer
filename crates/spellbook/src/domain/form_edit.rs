//! One edit a person makes in a generator's form, as `spellbook.formEdit` takes it.
//!
//! Each edit names its input and says one change. Rows and tick boxes are counted from 0, in
//! the order of the reply's `items`.
//!
//! | edit | what it changes |
//! |---|---|
//! | `{ "input": "model", "text": "task" }` | a text box or a menu; `""` empties it |
//! | `{ "input": "fields", "row": 1, "part": "kind", "text": "int" }` | one part of a list's row |
//! | `{ "input": "fields", "row": 0, "flag": "unique", "on": true }` | one flag of a list's row |
//! | `{ "input": "fields", "add_row": true }` | a blank row after the last |
//! | `{ "input": "fields", "remove_row": 2 }` | a list's row, dropped |
//! | `{ "input": "methods", "pick": 0, "on": false }` | one tick box |
//! | `{ "input": "tables", "rename": { "address": "Workout.entries", "name": "logs" } }` | a table's or column's name |
//! | `{ "input": "tables", "put_back": "Workout.entries" }` | the proposed name, back |
//! | `{ "input": "tables", "judge": { "address": "Workout.entries.sets.weight", "value": "table" } }` | a judgement |
//!
//! Any other shape is a malformed command.

use serde::Deserialize;
use serde_json::Value;

/// One edit to the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormEdit {
    /// A text box or a menu set to this text; `""` empties it.
    Text { input: String, text: String },
    /// A change to one row of a list input.
    Row { input: String, edit: RowEdit },
    /// One tick box of a picks input ticked (`on`) or unticked, counted from 0 over every box
    /// the form shows, the made ones too.
    Pick {
        input: String,
        index: usize,
        on: bool,
    },
    /// A change to a tables input's names or judgements.
    Table { input: String, edit: TableEdit },
}

/// A change to a list's rows. A row is counted from 0, in the order of the reply's `items`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowEdit {
    /// One part of a row set to this text.
    Part {
        row: usize,
        part: String,
        text: String,
    },
    /// One flag of a row set (`on`) or cleared.
    Flag { row: usize, flag: String, on: bool },
    /// A blank row after the last.
    Add,
    /// The row dropped.
    Remove { row: usize },
}

/// A change to a tables input, at a table's, a column's or a judgement's address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableEdit {
    /// The table or column at the address takes this name. An empty name, or the name the
    /// rules propose, is a put back.
    Rename { address: String, name: String },
    /// The table or column at the address takes the name the rules propose again, over a
    /// rename given or one the record holds; twice gives the same as once.
    PutBack { address: String },
    /// The judgement at the address is `inline` or `table`; any other value is a malformed
    /// command. `inline` also drops the names given to the value's own table.
    Judge { address: String, value: String },
}

/// The wire shapes of an edit, each with exactly its own fields, so one shape is never read as
/// another (`{ input, text }` is not a part edit missing its row).
#[derive(Deserialize)]
#[serde(untagged)]
enum WireEdit {
    Text(TextWire),
    Part(PartWire),
    Flag(FlagWire),
    AddRow(AddRowWire),
    RemoveRow(RemoveRowWire),
    Pick(PickWire),
    Rename(RenameWire),
    PutBack(PutBackWire),
    Judge(JudgeWire),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TextWire {
    input: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PartWire {
    input: String,
    row: usize,
    part: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FlagWire {
    input: String,
    row: usize,
    flag: String,
    on: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddRowWire {
    input: String,
    add_row: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RemoveRowWire {
    input: String,
    remove_row: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PickWire {
    input: String,
    pick: usize,
    on: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenameWire {
    input: String,
    rename: AddressName,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddressName {
    address: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PutBackWire {
    input: String,
    put_back: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JudgeWire {
    input: String,
    judge: AddressValue,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddressValue {
    address: String,
    value: String,
}

impl FormEdit {
    /// Reads the edit an editor sent, or says why it is not one.
    ///
    /// Example: `{ "input": "fields", "remove_row": 2 }` drops the third row of `fields`;
    /// `{ "input": "fields", "add_row": false }` and `{ "input": "fields", "row": -1, … }` are
    /// refused.
    pub fn read(json: &Value) -> Result<FormEdit, String> {
        match WireEdit::deserialize(json) {
            Ok(WireEdit::AddRow(AddRowWire { add_row: false, .. })) | Err(_) => {
                Err(not_an_edit_text())
            }
            Ok(wire) => Ok(FormEdit::of_wire(wire)),
        }
    }

    /// The edit a wire shape says.
    fn of_wire(wire: WireEdit) -> FormEdit {
        match wire {
            WireEdit::Text(TextWire { input, text }) => FormEdit::Text { input, text },
            WireEdit::Part(PartWire {
                input,
                row,
                part,
                text,
            }) => FormEdit::of_row(input, RowEdit::Part { row, part, text }),
            WireEdit::Flag(FlagWire {
                input,
                row,
                flag,
                on,
            }) => FormEdit::of_row(input, RowEdit::Flag { row, flag, on }),
            WireEdit::AddRow(AddRowWire { input, .. }) => FormEdit::of_row(input, RowEdit::Add),
            WireEdit::RemoveRow(RemoveRowWire { input, remove_row }) => {
                FormEdit::of_row(input, RowEdit::Remove { row: remove_row })
            }
            WireEdit::Pick(PickWire { input, pick, on }) => FormEdit::Pick {
                input,
                index: pick,
                on,
            },
            WireEdit::Rename(RenameWire { input, rename }) => FormEdit::of_table(
                input,
                TableEdit::Rename {
                    address: rename.address,
                    name: rename.name,
                },
            ),
            WireEdit::PutBack(PutBackWire { input, put_back }) => {
                FormEdit::of_table(input, TableEdit::PutBack { address: put_back })
            }
            WireEdit::Judge(JudgeWire { input, judge }) => FormEdit::of_table(
                input,
                TableEdit::Judge {
                    address: judge.address,
                    value: judge.value,
                },
            ),
        }
    }

    fn of_row(input: String, edit: RowEdit) -> FormEdit {
        FormEdit::Row { input, edit }
    }

    fn of_table(input: String, edit: TableEdit) -> FormEdit {
        FormEdit::Table { input, edit }
    }

    /// The input the edit changes.
    pub fn input(&self) -> &str {
        match self {
            FormEdit::Text { input, .. }
            | FormEdit::Row { input, .. }
            | FormEdit::Pick { input, .. }
            | FormEdit::Table { input, .. } => input,
        }
    }
}

/// What a malformed edit is told: the shapes an edit may have.
fn not_an_edit_text() -> String {
    "the edit should be one of { input, text }, { input, row, part, text }, \
     { input, row, flag, on }, { input, add_row: true }, { input, remove_row }, \
     { input, pick, on }, { input, rename: { address, name } }, { input, put_back }, \
     { input, judge: { address, value } }"
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(json: Value) -> FormEdit {
        FormEdit::read(&json).unwrap_or_else(|why| panic!("{why}"))
    }

    #[test]
    fn a_text_edit_is_read() {
        let edit = read(json!({ "input": "plural", "text": "" }));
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
    fn each_row_edit_is_read() {
        let row = |edit| FormEdit::Row {
            input: "fields".into(),
            edit,
        };
        assert_eq!(
            read(json!({ "input": "fields", "row": 1, "part": "kind", "text": "int" })),
            row(RowEdit::Part {
                row: 1,
                part: "kind".into(),
                text: "int".into()
            })
        );
        assert_eq!(
            read(json!({ "input": "fields", "row": 0, "flag": "unique", "on": true })),
            row(RowEdit::Flag {
                row: 0,
                flag: "unique".into(),
                on: true
            })
        );
        assert_eq!(
            read(json!({ "input": "fields", "add_row": true })),
            row(RowEdit::Add)
        );
        assert_eq!(
            read(json!({ "input": "fields", "remove_row": 2 })),
            row(RowEdit::Remove { row: 2 })
        );
    }

    #[test]
    fn a_pick_and_the_table_edits_are_read() {
        assert_eq!(
            read(json!({ "input": "methods", "pick": 0, "on": false })),
            FormEdit::Pick {
                input: "methods".into(),
                index: 0,
                on: false
            }
        );
        let table = |edit| FormEdit::Table {
            input: "tables".into(),
            edit,
        };
        assert_eq!(
            read(json!({ "input": "tables", "rename": { "address": "W.e", "name": "logs" } })),
            table(TableEdit::Rename {
                address: "W.e".into(),
                name: "logs".into()
            })
        );
        assert_eq!(
            read(json!({ "input": "tables", "put_back": "W.e" })),
            table(TableEdit::PutBack {
                address: "W.e".into()
            })
        );
        assert_eq!(
            read(json!({ "input": "tables", "judge": { "address": "W.w", "value": "table" } })),
            table(TableEdit::Judge {
                address: "W.w".into(),
                value: "table".into()
            })
        );
    }

    #[test]
    fn an_edit_of_another_shape_is_refused() {
        for refused in [
            json!({ "input": "fields" }),
            json!({ "input": "fields", "add_row": false }),
            json!({ "input": "fields", "row": -1, "part": "name", "text": "x" }),
            json!({ "input": "fields", "row": 0, "part": "name", "text": "x", "on": true }),
            json!({ "input": "fields", "colour": "red" }),
            json!("model=task"),
        ] {
            assert!(FormEdit::read(&refused).is_err(), "{refused}");
        }
    }
}
