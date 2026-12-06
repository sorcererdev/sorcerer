//! A list input's rows as the form edits them (`spellbook.formEdit`'s row edits): each item's
//! text as typed, in order. An edit rewrites only its own row, read with the list's pattern,
//! changed and written back ([`ItemPattern::item_text`]); every other item is kept as typed, so
//! an item the server could not read survives an edit of another row.
//!
//! A blank row, added and not yet filled, is an empty item: `title:text,` is `title` and a blank
//! row. A list whose only row is blank is written ` ` (one space), since `""` is no rows. The
//! form describes the list, and the plan takes it, with the blank rows left out
//! ([`ListRows::filled`]), so a blank row stops nothing.

use crate::domain::form_edit::RowEdit;
use crate::domain::list_items::{AppliesWhen, ItemPattern, ListItem};

/// The rows of a list, each item's text as typed (trimmed), a blank row as `""`.
///
/// Example: `title:text, owner:ref ,` is the rows `title:text`, `owner:ref` and a blank one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListRows {
    texts: Vec<String>,
}

/// Why a row edit cannot be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowStop {
    /// The row is past the last one (`rows` is how many there are).
    NoSuchRow { row: usize, rows: usize },
    /// The pattern has no part of this name.
    NoSuchPart(String),
    /// The pattern has no flag of this name.
    NoSuchFlag(String),
    /// The text cannot be written in a row and read back the same: it holds a `,` or a `:`, ends
    /// in `?`, or reads as a flag's word where it would stand.
    CannotWrite(String),
}

impl ListRows {
    /// The rows of a list's text: one blank row for a text of spaces alone, else each item.
    ///
    /// Example: `a:text,` is two rows, the second blank; ` ` is one blank row; `""` is none.
    pub fn read(pattern: &ItemPattern, text: &str) -> ListRows {
        let only_spaces = !text.is_empty() && text.trim().is_empty();
        let texts = match only_spaces {
            true => vec![String::new()],
            false => pattern.item_texts(text),
        };
        ListRows { texts }
    }

    /// The rows after one edit.
    ///
    /// Example: on `title:text,owner:ref`, setting row 1's `kind` to `int` gives
    /// `title:text,owner:int`; removing row 2 is [`RowStop::NoSuchRow`].
    pub fn edited(self, pattern: &ItemPattern, edit: &RowEdit) -> Result<ListRows, RowStop> {
        match edit {
            RowEdit::Part { row, part, text } => self.with_part(pattern, *row, part, text),
            RowEdit::Flag { row, flag, on } => self.with_flag(pattern, *row, flag, *on),
            RowEdit::Add => Ok(self.with_blank_row()),
            RowEdit::Remove { row } => self.without_row(*row),
        }
    }

    /// The row with one part set (trimmed). A part or flag the change stops applying to is
    /// cleared, as its cell is gone; one that did not apply before either is kept, so its
    /// problem is shown for the person to clear.
    ///
    /// Example: `owner:ref:tables` with its kind set to `text` is `owner:text`, since Points to
    /// applies to a `ref` alone.
    fn with_part(
        self,
        pattern: &ItemPattern,
        row: usize,
        part: &str,
        text: &str,
    ) -> Result<ListRows, RowStop> {
        if !pattern.has_part(part) {
            return Err(RowStop::NoSuchPart(part.to_string()));
        }
        let text = text.trim();
        self.with_item_changed(pattern, row, text, |before| {
            let after = with_part_text(before.clone(), part, text);
            without_what_stopped_applying(pattern, &before, after)
        })
    }

    /// The row with one flag set or cleared.
    fn with_flag(
        self,
        pattern: &ItemPattern,
        row: usize,
        flag: &str,
        on: bool,
    ) -> Result<ListRows, RowStop> {
        if !pattern.flags.iter().any(|known| known.name == flag) {
            return Err(RowStop::NoSuchFlag(flag.to_string()));
        }
        self.with_item_changed(pattern, row, flag, |item| with_flag_set(item, flag, on))
    }

    /// The rows with the item at `row` read, changed and written back. A change that would not
    /// read back the same (`typed` is what the person gave, for the sentence) is refused.
    fn with_item_changed(
        self,
        pattern: &ItemPattern,
        row: usize,
        typed: &str,
        change: impl FnOnce(ListItem) -> ListItem,
    ) -> Result<ListRows, RowStop> {
        let written = self.texts.get(row).ok_or(self.no_such_row(row))?;
        let item = change(pattern.item(written));
        let text = pattern.item_text(&item);
        if text.contains(',') || pattern.item(&text) != item {
            return Err(RowStop::CannotWrite(typed.to_string()));
        }
        let mut texts = self.texts;
        texts[row] = text;
        Ok(ListRows { texts })
    }

    /// The rows and a blank one after the last.
    fn with_blank_row(self) -> ListRows {
        let mut texts = self.texts;
        texts.push(String::new());
        ListRows { texts }
    }

    /// The rows without the one at `row`.
    fn without_row(self, row: usize) -> Result<ListRows, RowStop> {
        if row >= self.texts.len() {
            return Err(self.no_such_row(row));
        }
        let mut texts = self.texts;
        texts.remove(row);
        Ok(ListRows { texts })
    }

    fn no_such_row(&self, row: usize) -> RowStop {
        RowStop::NoSuchRow {
            row,
            rows: self.texts.len(),
        }
    }

    /// The rows as the form's `given` keeps them, the blank ones too, the way
    /// [`ListRows::read`] reads them back.
    ///
    /// Example: `title:text` and a blank row are `title:text,`; one blank row alone is ` `.
    pub fn written(&self) -> String {
        match self.texts.as_slice() {
            [only] if only.is_empty() => " ".to_string(),
            texts => texts.join(","),
        }
    }

    /// The rows as the form describes them and the plan takes them: the blank ones left out.
    ///
    /// Example: `title:text`, a blank row and `due:int` give `title:text,due:int`.
    pub fn filled(&self) -> String {
        let filled: Vec<&str> = self
            .texts
            .iter()
            .map(String::as_str)
            .filter(|text| !text.is_empty())
            .collect();
        filled.join(",")
    }

    /// Where the blank rows are, counted from 0, in order.
    pub fn blank_rows(&self) -> Vec<usize> {
        self.texts
            .iter()
            .enumerate()
            .filter(|(_, text)| text.is_empty())
            .map(|(row, _)| row)
            .collect()
    }
}

fn with_part_text(item: ListItem, part: &str, text: &str) -> ListItem {
    let parts = item
        .parts
        .into_iter()
        .map(|(name, before)| match name == part {
            true => (name, text.to_string()),
            false => (name, before),
        })
        .collect();
    ListItem { parts, ..item }
}

fn with_flag_set(item: ListItem, flag: &str, on: bool) -> ListItem {
    let flags = item
        .flags
        .into_iter()
        .map(|(name, before)| match name == flag {
            true => (name, on),
            false => (name, before),
        })
        .collect();
    ListItem { flags, ..item }
}

/// The item after a change, with each part and flag that applied before and no longer does
/// emptied.
fn without_what_stopped_applying(
    pattern: &ItemPattern,
    before: &ListItem,
    after: ListItem,
) -> ListItem {
    let stopped = |applies_when: &AppliesWhen| {
        applies_when.holds_for(before) && !applies_when.holds_for(&after)
    };
    let parts_stopped: Vec<&str> = pattern
        .parts
        .iter()
        .filter(|part| stopped(&part.applies_when))
        .map(|part| part.name.as_str())
        .collect();
    let flags_stopped: Vec<&str> = pattern
        .flags
        .iter()
        .filter(|flag| stopped(&flag.applies_when))
        .map(|flag| flag.name.as_str())
        .collect();
    let emptied = parts_stopped
        .iter()
        .fold(after, |item, part| with_part_text(item, part, ""));
    flags_stopped
        .iter()
        .fold(emptied, |item, flag| with_flag_set(item, flag, false))
}

/// The sentence a row edit is refused with, for the list input `input` labelled `label`. A row
/// past the end, or text that cannot be written, is the person's to hear (rows counted from 1);
/// a part or flag the pattern lacks is the editor's mistake, said in the command's words.
///
/// Example: `Fields has no row 3: it has 2.`; `the list fields has no part colour`.
pub fn row_stop_text(stop: &RowStop, input: &str, label: &str) -> String {
    match stop {
        RowStop::NoSuchRow { row, rows } => {
            format!(
                "{label} has no row {}: it has {rows}.",
                row.saturating_add(1)
            )
        }
        RowStop::NoSuchPart(part) => format!("the list {input} has no part {part}"),
        RowStop::NoSuchFlag(flag) => format!("the list {input} has no flag {flag}"),
        RowStop::CannotWrite(text) => {
            format!("\"{text}\" cannot be written in a row: use letters, digits and _.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::list_items::ItemFlag;
    use std::collections::BTreeMap;

    /// `{name}:{kind}:{target?}`, `target` for a `ref` alone, and `unique` for `text` alone.
    fn pattern() -> ItemPattern {
        let for_kind = |kind: &str| {
            AppliesWhen(BTreeMap::from([(
                "kind".to_string(),
                vec![kind.to_string()],
            )]))
        };
        let unique = ItemFlag {
            applies_when: for_kind("text"),
            ..ItemFlag::word("unique", "unique")
        };
        ItemPattern::parse("{name}:{kind}:{target?}")
            .unwrap()
            .with_part_applies_when("target", for_kind("ref"))
            .unwrap()
            .with_flag(unique)
            .unwrap()
    }

    fn edited(text: &str, edit: RowEdit) -> Result<String, RowStop> {
        ListRows::read(&pattern(), text)
            .edited(&pattern(), &edit)
            .map(|rows| rows.written())
    }

    fn part(row: usize, part: &str, text: &str) -> RowEdit {
        RowEdit::Part {
            row,
            part: part.into(),
            text: text.into(),
        }
    }

    #[test]
    fn a_part_edit_keeps_every_other_item_as_typed() {
        assert_eq!(
            edited("a:text,b:x:y:z:w , c", part(2, "kind", "int")),
            Ok("a:text,b:x:y:z:w,c:int".to_string())
        );
    }

    #[test]
    fn a_part_that_stops_applying_is_emptied() {
        assert_eq!(
            edited("o:ref:people", part(0, "kind", "text")),
            Ok("o:text".to_string())
        );
        assert_eq!(
            edited("t:text:unique", part(0, "kind", "int")),
            Ok("t:int".to_string())
        );
        assert_eq!(
            edited("t:int:x", part(0, "name", "u")),
            Ok("u:int:x".to_string()),
            "a part that did not apply before is kept, with its problem"
        );
    }

    #[test]
    fn blank_rows_are_kept_and_left_out_of_the_filled_text() {
        let added = ListRows::read(&pattern(), "")
            .edited(&pattern(), &RowEdit::Add)
            .unwrap();
        assert_eq!(added.written(), " ");
        assert_eq!(ListRows::read(&pattern(), " "), added);
        assert_eq!(added.filled(), "");
        assert_eq!(added.blank_rows(), [0]);
        let two = ListRows::read(&pattern(), "a:text,,b:int,");
        assert_eq!(two.filled(), "a:text,b:int");
        assert_eq!(two.blank_rows(), [1, 3]);
        assert_eq!(two.written(), "a:text,,b:int,");
    }

    #[test]
    fn a_flag_edit_writes_its_word_or_the_question_mark() {
        let flag = |on| RowEdit::Flag {
            row: 0,
            flag: "optional".into(),
            on,
        };
        assert_eq!(
            edited("a:text:unique", flag(true)),
            Ok("a:text:unique?".into())
        );
        assert_eq!(edited("a:text?", flag(false)), Ok("a:text".into()));
    }

    #[test]
    fn what_cannot_be_written_or_found_is_refused() {
        assert_eq!(
            edited("a:text", part(0, "name", "x:y")),
            Err(RowStop::CannotWrite("x:y".into()))
        );
        assert_eq!(
            edited("a:ref", part(0, "target", "unique")),
            Err(RowStop::CannotWrite("unique".into()))
        );
        assert_eq!(
            edited("a:text", part(1, "name", "b")),
            Err(RowStop::NoSuchRow { row: 1, rows: 1 })
        );
        assert_eq!(
            edited("a:text", RowEdit::Remove { row: 1 }),
            Err(RowStop::NoSuchRow { row: 1, rows: 1 })
        );
        let past_any_end = edited("a:text", part(usize::MAX, "name", "b")).unwrap_err();
        assert_eq!(
            row_stop_text(&past_any_end, "fields", "Fields"),
            format!("Fields has no row {}: it has 1.", usize::MAX)
        );
        assert_eq!(
            edited("a:text", part(0, "colour", "red")),
            Err(RowStop::NoSuchPart("colour".into()))
        );
    }
}
