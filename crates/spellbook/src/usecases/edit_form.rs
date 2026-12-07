//! The form after one edit, as `spellbook.formEdit` replies, and the form as `spellbook.form`
//! replies: the inputs described, what the person has edited (`given`, which the editor keeps
//! and sends back unread), and the inputs to send to `spellbook.plan` as the form stands.
//!
//! The server keeps nothing between requests: everything a reply depends on comes in with the
//! request.

use std::collections::BTreeMap;
use std::path::Path;

use crate::domain::form_edit::{FormEdit, RowEdit, TableEdit};
use crate::domain::form_given::FormGiven;
use crate::domain::generator::{Generator, Input, InputKind};
use crate::domain::inputs::{Given, root_pair_names};
use crate::domain::list_items::ItemPattern;
use crate::domain::list_rows::{ListRows, RowStop, row_stop_text};
use crate::domain::picks::{Made, PickState, TickBox, TickBoxes, tick_stop_text};
use crate::domain::table_changes::{ChangesStop, TableChanges, changes_stop_text};
use crate::domain::table_layout::{Judgement, RowStatus, judged_table_address};
use crate::domain::table_layout_text::status_word;
use crate::usecases::choices_for::InputSources;
use crate::usecases::describe_form::{Control, FormInput, FormItem, describe_form};
use crate::usecases::tables_form::TablesShown;

/// Where a form is drawn: the project's root folder, whose name is the built-in `project` as
/// the plan reads it, and the editor's current file relative to that root (or none), whose
/// root or feature an input with no default preselects.
pub struct FormPlace<'a> {
    pub project_root: &'a Path,
    pub here: Option<&'a Path>,
}

/// A form as an editor draws it, and what it sends next.
///
/// Example (JSON, for `shape` after `model` is set to `task`): `{ "given": { "version": 1,
/// "values": { "model": "task" } }, "inputs": [ … ], "plan_inputs": { "model": "task",
/// "plural": "tasks", "style": "plain" } }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditedForm {
    pub given: FormGiven,
    pub inputs: Vec<FormInput>,
    pub plan_inputs: BTreeMap<String, String>,
}

/// The form after the edit: the edited input's text after it is added to what the person has
/// edited so far, then the form is drawn as [`form_reply`] draws it.
///
/// What the edited text is:
/// - a text or menu edit: its text;
/// - a row edit: the list's rows (as given, else as the form shows them) with that one row
///   rewritten, added or dropped ([`ListRows`]);
/// - a tick: the names ticked in the form's value, with that box ticked or not ([`TickBoxes`]);
/// - a rename, put back or judgement: the tables input's changes (as given, else as the form
///   shows them) with that address set or dropped ([`TableChanges`]).
///
/// An edit naming an input the generator lacks, or one that does not fit its input (a row edit
/// on a text box, a judgement that is neither `inline` nor `table`), is
/// [`EditRefused::Malformed`], so a client's mistake is not kept in `given` for good. A row or
/// box past the end, a made box, or text a row or a change cannot hold is [`EditRefused::Stop`],
/// with the sentence to show. So is a tables edit after which the tables no longer lay out (a
/// name the form refuses or another table has, an address no row has): kept, it would leave the
/// form with no rows to mend it from. A form whose tables did not lay out before the edit takes
/// it, so a put back can still mend it.
///
/// Example: with `model = task` edited, setting `plural` to `""` gives `plural` the value `""`
/// (and its problem, `Plural is missing`) where it was `tasks`, and sends `plural = ""` to the
/// plan; on `fields = title:text,owner:ref`, setting row 1's `kind` to `int` gives
/// `title:text,owner:int`.
pub fn edit_form(
    sources: &InputSources,
    generator: &Generator,
    given: FormGiven,
    place: &FormPlace,
    edit: &FormEdit,
) -> Result<EditedForm, EditRefused> {
    let before = FormBeforeTheEdit {
        sources,
        generator,
        given: &given,
        place,
    };
    let text = before.text_after(edit)?;
    let after = form_reply(
        sources,
        generator,
        given.clone().with_value(edit.input(), &text),
        place,
    );
    before.tables_still_laid_out(edit, &after)?;
    Ok(after)
}

/// Why an edit was not made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditRefused {
    /// The edit does not fit the form (an input it lacks, a row edit on a text box): the
    /// editor's mistake, answered as a malformed command with this text.
    Malformed(String),
    /// The edit cannot be made, as a sentence for the person (`Fields has no row 3: it has
    /// 2.`), answered as a `stop`.
    Stop(String),
}

/// The form as it stood before an edit: what an edit of a list, tick boxes or tables starts
/// from.
struct FormBeforeTheEdit<'a> {
    sources: &'a InputSources<'a>,
    generator: &'a Generator,
    given: &'a FormGiven,
    place: &'a FormPlace<'a>,
}

impl FormBeforeTheEdit<'_> {
    /// The edited input's text once the edit is made.
    fn text_after(&self, edit: &FormEdit) -> Result<String, EditRefused> {
        let input = self.declared(edit.input())?;
        match edit {
            FormEdit::Text { text, .. } => Ok(text.clone()),
            FormEdit::Row { input: name, edit } => self.rows_after(name, input, edit),
            FormEdit::Pick {
                input: name,
                index,
                on,
            } => self.ticks_after(name, input, *index, *on),
            FormEdit::Table { input: name, edit } => self.changes_after(name, input, edit),
        }
    }

    /// The input the generator declares by this name.
    fn declared(&self, name: &str) -> Result<&Input, EditRefused> {
        self.generator
            .inputs
            .iter()
            .find(|(declared, _)| declared == name)
            .map(|(_, input)| input)
            .ok_or_else(|| EditRefused::Malformed(unknown_input_text(&self.generator.id, name)))
    }

    /// A list's text with one row edited.
    fn rows_after(&self, name: &str, input: &Input, edit: &RowEdit) -> Result<String, EditRefused> {
        let InputKind::List { pattern, .. } = &input.kind else {
            return Err(EditRefused::Malformed(not_a_list_text(name)));
        };
        let rows = ListRows::read(pattern, &self.text_now(name, input)?);
        rows.edited(pattern, edit)
            .map(|rows| rows.written())
            .map_err(|stop| row_refused(&stop, name, input))
    }

    /// The tick boxes' value with one box ticked or unticked, over the boxes the form shows.
    fn ticks_after(
        &self,
        name: &str,
        input: &Input,
        index: usize,
        on: bool,
    ) -> Result<String, EditRefused> {
        if !input.is_picks() {
            return Err(EditRefused::Malformed(not_tick_boxes_text(name)));
        }
        let shown = self.shown(name, input)?;
        tick_boxes_of(&shown)
            .ticked(&shown.value, index, on)
            .map_err(|stop| EditRefused::Stop(tick_stop_text(&stop, &shown.label)))
    }

    /// A tables input's changes with one address renamed, put back or judged.
    fn changes_after(
        &self,
        name: &str,
        input: &Input,
        edit: &TableEdit,
    ) -> Result<String, EditRefused> {
        if !input.lays_out_tables() {
            return Err(EditRefused::Malformed(not_tables_text(name)));
        }
        let changes = TableChanges::read(&self.text_now(name, input)?).map_err(changes_refused)?;
        let changed = match edit {
            TableEdit::Rename { address, name: new } => {
                self.renamed(changes, name, input, address, new)
            }
            TableEdit::PutBack { address } => self.put_back(changes, name, input, address),
            TableEdit::Judge { address, value } => judged(changes, address, value),
        };
        changed.map(|changes| changes.written())
    }

    /// The changes with the table or column at the address renamed. An emptied name box, or the
    /// name the rules propose for that row, is a put back, so a rename to the proposed name is
    /// not kept as a change.
    ///
    /// Example: `Workout.entries` renamed `entries`, which the rules propose, drops the change
    /// given there instead of giving `Workout.entries=entries`.
    fn renamed(
        &self,
        changes: TableChanges,
        name: &str,
        input: &Input,
        address: &str,
        new: &str,
    ) -> Result<TableChanges, EditRefused> {
        let shown = self.shown(name, input)?;
        if new.trim().is_empty() || proposed_name(&shown, address) == Some(new.trim()) {
            return self.put_back(changes, name, input, address);
        }
        changes.with(address, new).map_err(changes_refused)
    }

    /// The changes with the name the rules propose back at the address, whatever was there: the
    /// change given there is dropped, and when the record still renames the row (its status is
    /// then `from the record`), the proposed name is given, so it wins over the record. Put
    /// back twice gives the same as once.
    ///
    /// Example: `Workout.entries=logs` given, put back, is no change; with the record renaming
    /// `Workout.entries` to `workout_entries`, put back gives `Workout.entries=entries`, and so
    /// does a second put back, or a put back of a `logs` given over that record.
    fn put_back(
        &self,
        changes: TableChanges,
        name: &str,
        input: &Input,
        address: &str,
    ) -> Result<TableChanges, EditRefused> {
        let without = changes.without(address);
        let shown = self.shown_over(
            self.given.clone().with_value(name, &without.written()),
            name,
            input,
        )?;
        match proposed_over_the_record(&shown, address) {
            Some(proposed) => without.with(address, &proposed).map_err(changes_refused),
            None => Ok(without),
        }
    }

    /// `Ok` unless the edit is a tables edit after which the tables input lays out no tables
    /// while it did before; then the stop, with the sentence the layout stopped with.
    fn tables_still_laid_out(
        &self,
        edit: &FormEdit,
        after: &EditedForm,
    ) -> Result<(), EditRefused> {
        let FormEdit::Table { input: name, .. } = edit else {
            return Ok(());
        };
        let input = self.declared(name)?;
        let shown_after = after.inputs.iter().find(|shown| shown.name == *name);
        match shown_after {
            Some(after) if !lays_out(after) && lays_out(&self.shown(name, input)?) => {
                Err(EditRefused::Stop(
                    after
                        .problem
                        .clone()
                        .unwrap_or_else(|| tables_stopped_text(input.label_text())),
                ))
            }
            _ => Ok(()),
        }
    }

    /// The input's text before the edit: as the person edited it (a list's blank rows with it),
    /// else as the form shows it.
    fn text_now(&self, name: &str, input: &Input) -> Result<String, EditRefused> {
        match self.given.value(name) {
            Some(text) => Ok(text.to_string()),
            None => self.shown(name, input).map(|shown| shown.value),
        }
    }

    /// The input as the form shows it before the edit; a stop when the form leaves it out now
    /// (its `asked_when` does not hold).
    fn shown(&self, name: &str, input: &Input) -> Result<FormInput, EditRefused> {
        self.shown_over(self.given.clone(), name, input)
    }

    /// The input as the form shows it over these edits.
    fn shown_over(
        &self,
        given: FormGiven,
        name: &str,
        input: &Input,
    ) -> Result<FormInput, EditRefused> {
        form_reply(self.sources, self.generator, given, self.place)
            .inputs
            .into_iter()
            .find(|shown| shown.name == name)
            .ok_or_else(|| EditRefused::Stop(not_asked_text(input.label_text())))
    }
}

/// The tick boxes a picks input shows, each made or not.
fn tick_boxes_of(shown: &FormInput) -> TickBoxes {
    let Control::Picks { items } = &shown.control else {
        return TickBoxes::default();
    };
    TickBoxes(
        items
            .iter()
            .map(|item| TickBox {
                name: item.name.clone(),
                made: match item.state == PickState::Made.word() {
                    true => Made::Yes,
                    false => Made::No,
                },
            })
            .collect(),
    )
}

/// The changes with this judgement at the address. Choosing `inline` also drops what was given
/// under the value's own table (its name, its columns' names), which no row has once the value
/// is inlined; kept, it would stop the layout.
///
/// Example: `…weight=table,…weight#table=set_weights` judged `inline` is `…weight=inline`;
/// a value such as `logs` is no judgement, and a malformed command.
fn judged(changes: TableChanges, address: &str, value: &str) -> Result<TableChanges, EditRefused> {
    let judgement = Judgement::named(value.trim())
        .ok_or_else(|| EditRefused::Malformed(not_a_judgement_text(value)))?;
    let judged = changes
        .with(address, judgement.word())
        .map_err(changes_refused)?;
    Ok(match judgement {
        Judgement::Table => judged,
        Judgement::Inline => judged.without_under(&judged_table_address(address)),
    })
}

/// Whether a tables input lays its tables out (the layout did not stop).
fn lays_out(shown: &FormInput) -> bool {
    matches!(
        &shown.control,
        Control::Tables(TablesShown {
            tables: Some(_),
            ..
        })
    )
}

/// The name the rules propose for the table or column at the address; none for an address the
/// form does not show.
fn proposed_name<'f>(shown: &'f FormInput, address: &str) -> Option<&'f str> {
    table_rows(shown)
        .into_iter()
        .find(|(at, _, _)| *at == address)
        .map(|(_, _, proposed)| proposed)
}

/// The name the rules propose for the table or column at the address, when the record renamed
/// it (its status is `from the record`); none for another row or one the form does not show.
fn proposed_over_the_record(shown: &FormInput, address: &str) -> Option<String> {
    let from_the_record = status_word(RowStatus::FromRecord);
    table_rows(shown)
        .into_iter()
        .find(|(at, status, _)| *at == address && *status == from_the_record)
        .map(|(_, _, proposed)| proposed.to_string())
}

/// Each table and column row a tables input shows, as its address, status and proposed name;
/// none when the layout stopped.
fn table_rows(shown: &FormInput) -> Vec<(&str, &str, &str)> {
    let Control::Tables(TablesShown {
        tables: Some(tables),
        ..
    }) = &shown.control
    else {
        return Vec::new();
    };
    let table_rows = tables.iter().map(|table| {
        (
            table.address.as_str(),
            table.status,
            table.proposed.as_str(),
        )
    });
    let column_rows = tables.iter().flat_map(|table| {
        table.columns.iter().map(|column| {
            (
                column.address.as_str(),
                column.status,
                column.proposed.as_str(),
            )
        })
    });
    table_rows.chain(column_rows).collect()
}

/// A row edit refused: a part or flag the pattern lacks is the editor's mistake; a row past the
/// end, or text a row cannot hold, is the person's to hear.
fn row_refused(stop: &RowStop, name: &str, input: &Input) -> EditRefused {
    let text = row_stop_text(stop, name, input.label_text());
    match stop {
        RowStop::NoSuchPart(_) | RowStop::NoSuchFlag(_) => EditRefused::Malformed(text),
        RowStop::NoSuchRow { .. } | RowStop::CannotWrite(_) => EditRefused::Stop(text),
    }
}

fn changes_refused(stop: ChangesStop) -> EditRefused {
    EditRefused::Stop(changes_stop_text(&stop))
}

/// What an edit of an input the generator lacks is told: `the generator shape has no input
/// modle`.
fn unknown_input_text(generator: &str, input: &str) -> String {
    format!("the generator {generator} has no input {input}")
}

fn not_a_list_text(input: &str) -> String {
    format!("the input {input} is not a list")
}

fn not_tick_boxes_text(input: &str) -> String {
    format!("the input {input} is not tick boxes")
}

fn not_tables_text(input: &str) -> String {
    format!("the input {input} is not a tables input")
}

/// `a judgement is inline or table, not logs`.
fn not_a_judgement_text(value: &str) -> String {
    format!("a judgement is inline or table, not {value}")
}

/// `Tables would no longer lay out: change it back.`, when the layout gave no sentence.
fn tables_stopped_text(label: &str) -> String {
    format!("{label} would no longer lay out: change it back.")
}

/// `Methods is not in the form now: draw it again.`
fn not_asked_text(label: &str) -> String {
    format!("{label} is not in the form now: draw it again.")
}

/// The form for what the person has edited: each input described over the edits (and the
/// built-in `project`, as the plan has it), then the inputs to send to the plan. An input not
/// edited takes the value the plan would take, so its default keeps following the inputs it
/// reads. A list's blank rows are left out of what is described and sent, and shown again in
/// its items, each with no problem.
pub fn form_reply(
    sources: &InputSources,
    generator: &Generator,
    given: FormGiven,
    place: &FormPlace,
) -> EditedForm {
    let blank_rows = BlankRows::of(generator, &given);
    let as_the_plan_has_it = blank_rows
        .left_out_of(given.given())
        .with_project_folder(place.project_root);
    let described = describe_form(sources, generator, &as_the_plan_has_it, place.here);
    let inputs = blank_rows.shown_in(described.inputs);
    let plan_inputs = plan_inputs(&inputs, &given);
    EditedForm {
        given,
        inputs,
        plan_inputs,
    }
}

/// The edited lists that have blank rows: each list's name, pattern and rows.
struct BlankRows<'g> {
    lists: Vec<(&'g str, &'g ItemPattern, ListRows)>,
}

impl<'g> BlankRows<'g> {
    fn of(generator: &'g Generator, given: &FormGiven) -> BlankRows<'g> {
        let lists = generator
            .inputs
            .iter()
            .filter_map(|(name, input)| match (&input.kind, given.value(name)) {
                (InputKind::List { pattern, .. }, Some(text)) => {
                    Some((name.as_str(), pattern, ListRows::read(pattern, text)))
                }
                _ => None,
            })
            .filter(|(_, _, rows)| !rows.blank_rows().is_empty())
            .collect();
        BlankRows { lists }
    }

    /// The inputs given, each of these lists without its blank rows.
    fn left_out_of(&self, given: Given) -> Given {
        let mut values = given.0;
        for (name, _, rows) in &self.lists {
            values.insert(name.to_string(), rows.filled());
        }
        Given(values)
    }

    /// The inputs described, each of these lists with its blank rows back among its items.
    fn shown_in(&self, inputs: Vec<FormInput>) -> Vec<FormInput> {
        inputs
            .into_iter()
            .map(
                |input| match self.lists.iter().find(|(name, _, _)| *name == input.name) {
                    Some((_, pattern, rows)) => with_blank_items(input, pattern, rows),
                    None => input,
                },
            )
            .collect()
    }
}

/// A list input with a blank item at each blank row.
fn with_blank_items(input: FormInput, pattern: &ItemPattern, rows: &ListRows) -> FormInput {
    match input.control {
        Control::Rows {
            parts,
            flags,
            format,
            items,
        } => {
            let items = rows.blank_rows().into_iter().fold(items, |mut items, row| {
                items.insert(row.min(items.len()), FormItem::blank(pattern));
                items
            });
            FormInput {
                control: Control::Rows {
                    parts,
                    flags,
                    format,
                    items,
                },
                ..input
            }
        }
        control => FormInput { control, ..input },
    }
}

/// The inputs to send to `spellbook.plan` as the form stands, walked in the form's order: every
/// input the person edited (one emptied as `""`, so the plan does not fill its default again),
/// and every other input with a value whose default reads only inputs sent before it. The rest
/// is left out, and the plan works it out itself over what is sent.
///
/// Why the second rule: an input the person did not type is sent only when the plan would take
/// the same value anyway. The form works a default out over the same inputs before it as the
/// plan, but not always over the same values: the form has no `timestamp` (the plan issues
/// one), so a default over it cannot be filled and is empty, and an input whose default reads
/// that one is filled over the empty text. Sending only what reads sent inputs leaves the whole
/// chain to the plan. A choice preselected from the editor's current file has no default, so
/// it is sent: the plan has no current file.
///
/// Example: on `shape`, `model = task` typed and `plural` emptied give `{ "model": "task",
/// "plural": "", "style": "plain" }`; `feature`, empty and not edited, is left out. With
/// `stamp` defaulting to `m{= timestamp =}` and `file` to `{= stamp =}_init`, the form shows
/// `stamp` empty and `file` as `_init`, and sends neither; the plan makes them
/// `m20261122120000` and `m20261122120000_init`. Once `stamp` is typed (`m1`), `file` (`m1_init`)
/// is sent too.
fn plan_inputs(inputs: &[FormInput], given: &FormGiven) -> BTreeMap<String, String> {
    inputs.iter().fold(BTreeMap::new(), |mut sent, input| {
        if given.is_edited(&input.name) || is_the_plans_value(input, inputs, &sent) {
            sent.insert(input.name.clone(), input.value.clone());
        }
        sent
    })
}

/// Whether an input the person did not edit has the value the plan would take: it has one, and
/// each input its default reads is sent already (a name no input of the form gives, such as an
/// input `asked_when` leaves out, reads the same in both).
fn is_the_plans_value(
    input: &FormInput,
    inputs: &[FormInput],
    sent: &BTreeMap<String, String>,
) -> bool {
    !input.value.is_empty()
        && input
            .default_uses
            .iter()
            .filter_map(|used| input_read_as(used, inputs))
            .all(|source| sent.contains_key(source))
}

/// The input of the form a default reads by this name: the input of that name, else the root
/// input whose feature, file or fact it is (`root_feature` is `root`'s).
fn input_read_as<'f>(used: &str, inputs: &'f [FormInput]) -> Option<&'f str> {
    let names = || inputs.iter().map(|input| input.name.as_str());
    names()
        .find(|name| *name == used)
        .or_else(|| names().find(|name| root_pair_names(name).iter().any(|pair| pair == used)))
}
