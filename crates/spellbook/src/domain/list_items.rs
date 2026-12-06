//! A list input's items: the pattern one item follows (`item = "{name}:{kind}:{target?}"`) with
//! its flags, and a typed value (`title:text:unique,project:ref:projects,notes:text?`) read into
//! items by it, each with the one problem a person would fix first.
//!
//! Reading an item: a trailing `?` sets the built-in flag `optional`; then trailing `:<word>`
//! segments that are declared flag words set those flags, in any order; the rest is split on `:`
//! into the parts, named by the pattern in order. A part marked `?` in the pattern may be left
//! off the end. So `title:text:unique?` is the parts `title` and `text` with both flags set.
//!
//! The problems are in the form's words (`Choose a kind for "date".`), so the window and the
//! plan's stop say the same sentence, and neither quotes the comma syntax.

use std::collections::BTreeMap;

use serde::Serialize;
use sorcerer_core::domain::name_forms::apply_filter;
use sorcerer_core::domain::template_blocks::Datum;

use crate::domain::inputs::is_a_name;
use crate::domain::tables::{Rows, Tables};

/// The shape of one item: its parts in order, and its flags.
///
/// Example: `{name}:{kind}:{target?}` with a flag `unique` has the parts `name`, `kind` (both
/// required) and `target` (may be left out), and the flags `unique` and `optional`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemPattern {
    pub parts: Vec<ItemPart>,
    /// The declared flags in the file's order, then the built-in `optional`.
    pub flags: Vec<ItemFlag>,
}

/// One part of an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemPart {
    pub name: String,
    /// Whether the part may not be left off the end of an item (`{kind}`, not `{target?}`).
    pub required: bool,
    /// What the form calls it: the pack's `label`, else the name in sentence case (`Due on`).
    pub label: String,
    /// Whether the pack wrote the label, or it is the part's name.
    pub label_from: LabelFrom,
    /// The items the part is for (`{ kind = ["ref"] }`); every item when empty.
    pub applies_when: AppliesWhen,
    /// The keys of its `keys_of` table the part's menu leaves out (`except = ["ref"]`): an
    /// item naming one is refused as if the table did not have it.
    pub except: Vec<String>,
}

/// Where a part's label comes from. A typed part's label the pack wrote reads as what the part
/// does (`Points to`: `Choose what "owner" points to.`); one made from the name is a noun
/// (`Target`: `Choose a target for "owner".`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelFrom {
    Pack,
    Name,
}

/// A flag an item may have: on or off, written as a word after the parts (`:unique`) or, for
/// the built-in `optional`, as a `?` at the end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemFlag {
    pub name: String,
    pub spelling: FlagSpelling,
    /// What the form calls it: the pack's `label`, else the name in sentence case.
    pub label: String,
    pub help: Option<String>,
    /// The items the flag is for; every item when empty.
    pub applies_when: AppliesWhen,
}

/// How a flag is written in the comma text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlagSpelling {
    /// The built-in `optional`: a `?` after the item.
    QuestionMark,
    /// A declared flag: `:<word>` after the parts.
    Word(String),
}

/// `applies_when = { kind = ["text", "int"] }`: the values another part must have for a part
/// or a flag to apply to an item. Empty means it applies to every item.
///
/// Example: with `{ kind = ["ref"] }`, the item `owner:ref:people` has it and `title:text` does
/// not.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppliesWhen(pub BTreeMap<String, Vec<String>>);

/// One item read: each part's name and text in the pattern's order (a part left out is empty),
/// then each flag's name and whether it is set, in the pattern's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListItem {
    pub parts: Vec<(String, String)>,
    pub flags: Vec<(String, bool)>,
}

/// One item read, with the first thing wrong with it as a sentence, or none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadItem {
    pub item: ListItem,
    pub problem: Option<String>,
}

/// Every item of a typed value, each with its problem.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReadItems(pub Vec<ReadItem>);

/// The lookup tables a list's parts are checked against (`keys_of = { kind = "kinds" }`), with
/// the tables themselves.
#[derive(Debug, Clone, Copy)]
pub struct PartKeys<'a> {
    pub keys_of: &'a BTreeMap<String, String>,
    pub tables: &'a Tables,
}

/// One value a menu offers: the value written in the comma text, and the row's `label` column
/// when its table has one.
///
/// Example (JSON): `{ "value": "ref", "label": "reference: points to a row in another table" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Choice {
    pub value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// The built-in flag an item's trailing `?` sets; no part or other flag may take its name.
pub const OPTIONAL: &str = "optional";

/// The column of a lookup table that labels its rows in a menu.
const LABEL_COLUMN: &str = "label";

impl ItemPattern {
    /// Reads a pattern: parts separated by `:`, each `{part}` or `{part?}`, the optional ones
    /// last. The pattern has the built-in flag `optional` and no other until
    /// [`ItemPattern::with_flag`] adds one.
    ///
    /// Example: `ItemPattern::parse("{name}:{kind}")` has two required parts;
    /// `ItemPattern::parse("{a?}:{b}")` is refused (an optional part comes only at the end).
    pub fn parse(text: &str) -> Result<ItemPattern, String> {
        let parts = text
            .split(':')
            .map(pattern_part)
            .collect::<Result<Vec<_>, _>>()?;
        refuse_required_after_optional(&parts)?;
        refuse_repeated_parts(&parts)?;
        Ok(ItemPattern {
            parts,
            flags: vec![ItemFlag::optional()],
        })
    }

    /// This pattern with a part's label set.
    pub fn with_part_label(self, part: &str, label: String) -> ItemPattern {
        self.with_part_changed(part, |found| {
            found.label = label;
            found.label_from = LabelFrom::Pack;
        })
    }

    /// This pattern with the items a part applies to. The parts `applies_when` names must be
    /// other parts of the pattern.
    ///
    /// Example: on `{name}:{kind}:{target?}`, `target` may apply when `{ kind = ["ref"] }`;
    /// `{ colour = ["red"] }` is refused.
    pub fn with_part_applies_when(
        self,
        part: &str,
        applies_when: AppliesWhen,
    ) -> Result<ItemPattern, String> {
        self.refuse_unknown_applies_when(part, &applies_when)?;
        Ok(self.with_part_changed(part, |found| found.applies_when = applies_when))
    }

    /// This pattern with the keys a part's menu leaves out.
    ///
    /// Example: `kind` with `except = ["ref"]` offers every kind but `ref`, and `owner:ref`
    /// is refused.
    pub fn with_part_except(self, part: &str, except: Vec<String>) -> ItemPattern {
        self.with_part_changed(part, |found| found.except = except)
    }

    /// This pattern with one more declared flag, placed before the built-in `optional`. A flag
    /// may not be named like a part or another flag, its word must be a name, and no two flags
    /// share a word.
    ///
    /// Example: adding `unique` (word `unique`) to `{name}:{kind}` makes `title:text:unique`
    /// read with `unique` set.
    pub fn with_flag(self, flag: ItemFlag) -> Result<ItemPattern, String> {
        self.refuse_flag_clash(&flag)?;
        self.refuse_unknown_applies_when(&flag.name, &flag.applies_when)?;
        let mut flags = self.flags;
        flags.insert(flags.len() - 1, flag);
        Ok(ItemPattern { flags, ..self })
    }

    /// This pattern with the built-in `optional` flag's label and help set.
    pub fn with_optional_words(self, label: Option<String>, help: Option<String>) -> ItemPattern {
        let flags = self
            .flags
            .into_iter()
            .map(|flag| match flag.spelling {
                FlagSpelling::QuestionMark => ItemFlag {
                    label: label.clone().unwrap_or(flag.label),
                    help: help.clone(),
                    ..flag
                },
                FlagSpelling::Word(_) => flag,
            })
            .collect();
        ItemPattern { flags, ..self }
    }

    /// The pattern as written: `{name}:{kind}:{target?}`.
    pub fn written(&self) -> String {
        self.parts
            .iter()
            .map(|part| match part.required {
                true => format!("{{{}}}", part.name),
                false => format!("{{{}?}}", part.name),
            })
            .collect::<Vec<_>>()
            .join(":")
    }

    /// How to write the value on the command line, built from the parts and the flags.
    ///
    /// Example: `{name}:{kind}:{target?}` with the flag `unique` gives
    /// `Write each as name:kind[:target][:unique][?], separated by commas.`
    pub fn format_line(&self) -> String {
        let parts = self
            .parts
            .iter()
            .enumerate()
            .map(|(at, part)| match (at, part.required) {
                (0, _) => part.name.clone(),
                (_, true) => format!(":{}", part.name),
                (_, false) => format!("[:{}]", part.name),
            });
        let flags = self.flags.iter().map(|flag| match &flag.spelling {
            FlagSpelling::Word(word) => format!("[:{word}]"),
            FlagSpelling::QuestionMark => "[?]".to_string(),
        });
        let one: String = parts.chain(flags).collect();
        format!("Write each as {one}, separated by commas.")
    }

    /// Whether the pattern has a part of this name.
    pub fn has_part(&self, name: &str) -> bool {
        self.parts.iter().any(|part| part.name == name)
    }

    /// The names an item has in a template: the pattern's parts, then its flags.
    ///
    /// Example: `{name}:{kind}` with the flag `unique` gives
    /// `["name", "kind", "unique", "optional"]`.
    pub fn item_parts(&self) -> Vec<&str> {
        self.parts
            .iter()
            .map(|part| part.name.as_str())
            .chain(self.flags.iter().map(|flag| flag.name.as_str()))
            .collect()
    }

    /// The pattern's parts alone, without its flags: the parts of an item that are text.
    ///
    /// Example: `{name}:{kind}` with the flag `unique` gives `["name", "kind"]`.
    pub fn text_parts(&self) -> Vec<&str> {
        self.parts.iter().map(|part| part.name.as_str()).collect()
    }

    /// Reads a typed value into its items, each with its problem. Items are separated by `,`
    /// and trimmed; an empty value is no items.
    ///
    /// Example: with `{name}:{kind}:{target?}`, the flag `unique` and
    /// `keys_of = { kind = "kinds" }`, `title:text:unique,due:dat` gives two items: `title`
    /// with `unique` set and no problem, and `due` with the problem
    /// `"dat" is not a kind: choose int or text.`
    pub fn read_items(&self, text: &str, keys: PartKeys) -> ReadItems {
        if text.trim().is_empty() {
            return ReadItems::default();
        }
        ReadItems(
            text.split(',')
                .map(str::trim)
                .map(|written| self.read_item(written, keys))
                .collect(),
        )
    }

    /// Each item of a typed value as text, split as [`ItemPattern::read_items`] splits it: by
    /// `,`, each trimmed, an empty value being no items. An empty item stays, as `""`.
    ///
    /// Example: `title:text, owner:ref ,,notes` gives `["title:text", "owner:ref", "",
    /// "notes"]`; `""` gives none.
    pub fn item_texts(&self, text: &str) -> Vec<String> {
        if text.trim().is_empty() {
            return Vec::new();
        }
        text.split(',')
            .map(|item| item.trim().to_string())
            .collect()
    }

    /// One item as written, read into its parts and flags and not checked.
    ///
    /// Example: with `{name}:{kind}:{target?}` and the flag `unique`, `title:text:unique?` is
    /// `title` and `text` with `unique` and `optional` set.
    pub fn item(&self, written: &str) -> ListItem {
        self.split_item(written).item
    }

    /// An item as the comma text writes it, the way [`ItemPattern::item`] reads it back: the
    /// parts joined by `:` with the empty ones at the end left off, then `:<word>` for each
    /// declared flag set, then `?` when it is optional (the built-in flag is the pattern's
    /// last). An item with nothing in it is `""`.
    ///
    /// Example: `title`, `text` and an empty target with `unique` and `optional` set is
    /// `title:text:unique?`; an empty name, `int` and an empty target is `:int`.
    pub fn item_text(&self, item: &ListItem) -> String {
        let parts: Vec<&str> = self
            .parts
            .iter()
            .map(|part| item.part(&part.name).unwrap_or_default())
            .collect();
        let typed = parts
            .iter()
            .rposition(|text| !text.is_empty())
            .map_or(0, |last| last + 1);
        let flags: String = self
            .flags
            .iter()
            .filter(|flag| item.flag(&flag.name))
            .map(|flag| match &flag.spelling {
                FlagSpelling::Word(word) => format!(":{word}"),
                FlagSpelling::QuestionMark => "?".to_string(),
            })
            .collect();
        format!("{}{flags}", parts[..typed].join(":"))
    }

    /// One item: its parts and flags as written, then the first problem with it.
    fn read_item(&self, written: &str, keys: PartKeys) -> ReadItem {
        let split = self.split_item(written);
        let problem = match (written.is_empty(), split.too_many_parts) {
            (true, _) => Some(empty_item_text()),
            (false, true) => Some(too_many_parts_text(written)),
            (false, false) => self.first_problem(&split.item, keys),
        };
        ReadItem {
            item: split.item,
            problem,
        }
    }

    /// An item split into its parts and flags: `?` off the end, then the flag words, then the
    /// parts.
    fn split_item(&self, written: &str) -> SplitItem {
        let (bare, question_mark) = match written.strip_suffix('?') {
            Some(bare) => (bare, true),
            None => (written, false),
        };
        let segments: Vec<&str> = bare.split(':').map(str::trim).collect();
        let (texts, words) = self.trailing_flag_words(&segments);
        let parts = self
            .parts
            .iter()
            .enumerate()
            .map(|(at, part)| {
                let text = texts.get(at).copied().unwrap_or_default();
                (part.name.clone(), text.to_string())
            })
            .collect();
        let flags = self
            .flags
            .iter()
            .map(|flag| {
                let set = match &flag.spelling {
                    FlagSpelling::QuestionMark => question_mark,
                    FlagSpelling::Word(word) => words.contains(&word.as_str()),
                };
                (flag.name.clone(), set)
            })
            .collect();
        SplitItem {
            item: ListItem { parts, flags },
            too_many_parts: texts.len() > self.parts.len(),
        }
    }

    /// The segments before the trailing flag words, and those words. The first segment is
    /// never a flag word, so `unique` alone is a name.
    fn trailing_flag_words<'w>(&self, segments: &[&'w str]) -> (Vec<&'w str>, Vec<&'w str>) {
        match segments.split_last() {
            Some((last, rest)) if !rest.is_empty() && self.is_flag_word(last) => {
                let (texts, mut words) = self.trailing_flag_words(rest);
                words.push(last);
                (texts, words)
            }
            _ => (segments.to_vec(), Vec::new()),
        }
    }

    fn is_flag_word(&self, segment: &str) -> bool {
        self.flags
            .iter()
            .any(|flag| flag.spelling == FlagSpelling::Word(segment.to_string()))
    }

    /// The first problem of an item: its parts in order, then its flags.
    fn first_problem(&self, item: &ListItem, keys: PartKeys) -> Option<String> {
        self.parts
            .iter()
            .find_map(|part| self.part_problem(part, item, keys))
            .or_else(|| {
                self.flags
                    .iter()
                    .find_map(|flag| self.flag_problem(flag, item, keys))
            })
    }

    /// What is wrong with one part of an item: empty where it is needed, filled where it does
    /// not apply, not a name, or not one of its table's rows.
    fn part_problem(&self, part: &ItemPart, item: &ListItem, keys: PartKeys) -> Option<String> {
        let text = item.part(&part.name).unwrap_or_default();
        let applies = part.applies_when.holds_for(item);
        if text.is_empty() {
            return (applies && part.needed()).then(|| self.choose_text(part, item, keys));
        }
        if !applies {
            return Some(self.part_does_not_apply_text(part, item, text, keys));
        }
        if !is_a_part_name(text) {
            return Some(not_a_name_text(text));
        }
        let choices = keys.offered(part)?;
        (!choices.iter().any(|choice| choice.value == text))
            .then(|| not_a_choice_text(text, &part.label, &choices))
    }

    /// A flag set on an item it does not apply to.
    fn flag_problem(&self, flag: &ItemFlag, item: &ListItem, keys: PartKeys) -> Option<String> {
        (item.flag(&flag.name) && !flag.applies_when.holds_for(item))
            .then(|| self.flag_does_not_apply_text(flag, item, keys))
    }

    /// Refuses a flag named like a part or another flag, or whose word is not a name or is
    /// another flag's.
    fn refuse_flag_clash(&self, flag: &ItemFlag) -> Result<(), String> {
        if self.has_part(&flag.name) {
            return Err(format!(
                "a flag may not be named like the part `{}`",
                flag.name
            ));
        }
        if self.flags.iter().any(|known| known.name == flag.name) {
            return Err(format!("the flag `{}` is declared twice", flag.name));
        }
        let FlagSpelling::Word(word) = &flag.spelling else {
            return Ok(());
        };
        if !is_a_part_name(word) {
            return Err(format!("word \"{word}\" is not a name"));
        }
        match self
            .flags
            .iter()
            .find(|known| known.spelling == flag.spelling)
        {
            Some(known) => Err(format!(
                "word \"{word}\" is also the word of the flag `{}`",
                known.name
            )),
            None => Ok(()),
        }
    }

    /// Refuses an `applies_when` naming a part the pattern lacks, or the thing itself.
    fn refuse_unknown_applies_when(
        &self,
        owner: &str,
        applies_when: &AppliesWhen,
    ) -> Result<(), String> {
        match applies_when
            .0
            .keys()
            .find(|part| !self.has_part(part) || *part == owner)
        {
            Some(part) if part == owner => Err(format!(
                "applies_when names `{part}` itself; name another part"
            )),
            Some(part) => Err(format!(
                "applies_when names `{part}`, which is not a part of `{}`",
                self.written()
            )),
            None => Ok(()),
        }
    }

    fn with_part_changed(self, part: &str, change: impl FnOnce(&mut ItemPart)) -> ItemPattern {
        let mut parts = self.parts;
        if let Some(found) = parts.iter_mut().find(|found| found.name == part) {
            change(found);
        }
        ItemPattern { parts, ..self }
    }

    fn part_label(&self, name: &str) -> String {
        self.parts
            .iter()
            .find(|part| part.name == name)
            .map_or_else(|| name.to_string(), |part| part.label.clone())
    }

    /// Asks for a needed part left empty: `Choose a kind for "date".` for a part with a menu or
    /// a label made from its name, `Choose what "project" points to.` for one typed whose label
    /// the pack wrote, and for the first part, which names the item, `Give every row a name.`
    fn choose_text(&self, part: &ItemPart, item: &ListItem, keys: PartKeys) -> String {
        let name = item.name();
        let label = lowercase_label(&part.label);
        match (name.is_empty(), part.label_reads_as_a_verb(keys)) {
            (true, _) => format!("Give every row {}.", with_article(&label)),
            (false, false) => format!("Choose {} for \"{name}\".", with_article(&label)),
            (false, true) => format!("Choose what \"{name}\" {label}."),
        }
    }

    /// `"title" is text, so it points to nothing: clear "projects".`, or with a label that is
    /// a noun, `… so it has no target: clear "projects".`
    fn part_does_not_apply_text(
        &self,
        part: &ItemPart,
        item: &ListItem,
        text: &str,
        keys: PartKeys,
    ) -> String {
        let label = lowercase_label(&part.label);
        let lacks = match part.label_reads_as_a_verb(keys) {
            true => format!("{label} nothing"),
            false => format!("has no {label}"),
        };
        format!(
            "{}, so it {lacks}: clear \"{text}\".",
            self.why_not_text(&part.applies_when, item, keys)
        )
    }

    /// `"done" is bool, so it cannot be unique: clear Unique.`
    fn flag_does_not_apply_text(&self, flag: &ItemFlag, item: &ListItem, keys: PartKeys) -> String {
        format!(
            "{}, so it cannot be {}: clear {}.",
            self.why_not_text(&flag.applies_when, item, keys),
            lowercase_label(&flag.label),
            flag.label
        )
    }

    /// Why something does not apply to an item: `"title" is text`, or `"title" has no kind`. A
    /// value of a menu is called by its choice's short name, as the form shows it
    /// (`"owner" is reference`, not `ref`).
    fn why_not_text(&self, applies_when: &AppliesWhen, item: &ListItem, keys: PartKeys) -> String {
        let name = item.name();
        match applies_when.first_unmet(item) {
            Some((part, value)) if !value.is_empty() => {
                format!("\"{name}\" is {}", keys.short_name(part, value))
            }
            Some((part, _)) => format!(
                "\"{name}\" has no {}",
                lowercase_label(&self.part_label(part))
            ),
            None => format!("\"{name}\""),
        }
    }
}

/// An item split up, before it is checked.
struct SplitItem {
    item: ListItem,
    too_many_parts: bool,
}

impl ItemPart {
    /// Whether an item it applies to must fill it: a part the pattern requires, or one with an
    /// `applies_when` (it exists for those items).
    pub fn needed(&self) -> bool {
        self.required || !self.applies_when.is_always()
    }

    /// Whether a sentence may use the label as what the part does (`Points to`): a typed part
    /// whose label the pack wrote. A menu's label, or one made from the name, is a noun.
    fn label_reads_as_a_verb(&self, keys: PartKeys) -> bool {
        self.label_from == LabelFrom::Pack && keys.choices(&self.name).is_none()
    }
}

impl ItemFlag {
    /// A declared flag written `:<word>`, labelled by its name until the pack labels it.
    ///
    /// Example: `ItemFlag::word("unique", "unique")` is labelled `Unique`.
    pub fn word(name: &str, word: &str) -> ItemFlag {
        ItemFlag {
            name: name.to_string(),
            spelling: FlagSpelling::Word(word.to_string()),
            label: sentence_case(name),
            help: None,
            applies_when: AppliesWhen::default(),
        }
    }

    /// The built-in flag a trailing `?` sets.
    fn optional() -> ItemFlag {
        ItemFlag {
            spelling: FlagSpelling::QuestionMark,
            ..ItemFlag::word(OPTIONAL, OPTIONAL)
        }
    }
}

impl AppliesWhen {
    /// Whether it applies to every item (nothing is asked of the other parts).
    pub fn is_always(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether the item's parts have the values asked for.
    pub fn holds_for(&self, item: &ListItem) -> bool {
        self.first_unmet(item).is_none()
    }

    /// The first part whose value is not one asked for, with the item's value of it.
    fn first_unmet<'i>(&'i self, item: &'i ListItem) -> Option<(&'i str, &'i str)> {
        self.0.iter().find_map(|(part, wanted)| {
            let value = item.part(part).unwrap_or_default();
            (!wanted.iter().any(|one| one == value)).then_some((part.as_str(), value))
        })
    }
}

impl ListItem {
    /// The item as a template reads it: each part as text, and each flag as a flag.
    pub fn datum(&self) -> Datum {
        let parts = self
            .parts
            .iter()
            .map(|(name, text)| (name.clone(), Datum::Text(text.clone())));
        let flags = self
            .flags
            .iter()
            .map(|(name, set)| (name.clone(), Datum::Flag(*set)));
        Datum::Record(parts.chain(flags).collect())
    }

    /// The text of the part with this name.
    pub fn part(&self, name: &str) -> Option<&str> {
        self.parts
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, text)| text.as_str())
    }

    /// Whether the flag with this name is set.
    pub fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|(known, set)| known == name && *set)
    }

    /// What the item is called: its first part (`title` in `title:text`).
    pub fn name(&self) -> &str {
        self.parts.first().map_or("", |(_, text)| text.as_str())
    }
}

impl ReadItem {
    /// The item with this problem, when it had none yet.
    pub fn with_problem(self, problem: String) -> ReadItem {
        ReadItem {
            problem: self.problem.or(Some(problem)),
            ..self
        }
    }
}

impl ReadItems {
    /// The first item's problem, in the order the items are written: what the plan stops with.
    pub fn first_problem(&self) -> Option<&str> {
        self.0.iter().find_map(|read| read.problem.as_deref())
    }

    /// The items, problems left out.
    pub fn items(&self) -> Vec<ListItem> {
        self.0.iter().map(|read| read.item.clone()).collect()
    }
}

impl PartKeys<'_> {
    /// The rows a part must be one of, when `keys_of` ties it to a table.
    pub fn rows(&self, part: &str) -> Option<&Rows> {
        self.keys_of
            .get(part)
            .and_then(|table| self.tables.rows(table))
    }

    /// The values a part must be one of, each with its row's `label`, when `keys_of` ties it
    /// to a table.
    pub fn choices(&self, part: &str) -> Option<Vec<Choice>> {
        let rows = self.rows(part)?;
        Some(
            rows.iter()
                .map(|(key, cells)| Choice {
                    value: key.clone(),
                    label: cells.get(LABEL_COLUMN).cloned(),
                })
                .collect(),
        )
    }

    /// The values a part's menu offers: its table's keys, each with its row's `label`, less
    /// the part's `except`; `None` when `keys_of` ties the part to no table.
    ///
    /// Example: `kind` over the kinds `bool`, `int`, `ref` and `text` with `except = ["ref"]`
    /// offers `bool`, `int` and `text`.
    pub fn offered(&self, part: &ItemPart) -> Option<Vec<Choice>> {
        let choices = self.choices(&part.name)?;
        Some(
            choices
                .into_iter()
                .filter(|choice| !part.except.contains(&choice.value))
                .collect(),
        )
    }

    /// What a sentence calls a part's value: its choice's short name when the part has a menu
    /// and the value is one of it, else the value.
    ///
    /// Example: `kind` = `ref`, labelled `reference: points to …`, is `reference`.
    fn short_name(&self, part: &str, value: &str) -> String {
        self.choices(part)
            .and_then(|choices| choices.into_iter().find(|choice| choice.value == value))
            .map_or_else(
                || value.to_string(),
                |choice| choice.short_name().to_string(),
            )
    }
}

impl Choice {
    /// A choice offered without a label.
    pub fn plain(value: &str) -> Choice {
        Choice {
            value: value.to_string(),
            label: None,
        }
    }

    /// What a sentence calls the choice: the label's words before its `:`, else the value.
    ///
    /// Example: the label `reference: points to a row in another table` gives `reference`.
    fn short_name(&self) -> &str {
        self.label
            .as_deref()
            .and_then(|label| label.split_once(": "))
            .map_or(self.value.as_str(), |(head, _)| head)
    }
}

fn pattern_part(written: &str) -> Result<ItemPart, String> {
    let inside = written
        .trim()
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
        .ok_or_else(|| {
            format!("`{written}` is not a part; write each part as {{name}} or {{name?}}")
        })?;
    let (name, required) = match inside.strip_suffix('?') {
        Some(name) => (name, false),
        None => (inside, true),
    };
    if !is_a_part_name(name) {
        return Err(format!("`{name}` is not a name for a part"));
    }
    if name == OPTIONAL {
        return Err(format!(
            "a part may not be named `{OPTIONAL}` (an item's trailing `?` sets it)"
        ));
    }
    Ok(ItemPart {
        name: name.to_string(),
        required,
        label: sentence_case(name),
        label_from: LabelFrom::Name,
        applies_when: AppliesWhen::default(),
        except: Vec::new(),
    })
}

fn refuse_required_after_optional(parts: &[ItemPart]) -> Result<(), String> {
    let first_optional = parts.iter().position(|part| !part.required);
    match first_optional.and_then(|at| parts[at..].iter().find(|part| part.required)) {
        Some(part) => Err(format!(
            "`{{{}}}` comes after an optional part; optional parts come only at the end",
            part.name
        )),
        None => Ok(()),
    }
}

fn refuse_repeated_parts(parts: &[ItemPart]) -> Result<(), String> {
    match parts
        .iter()
        .enumerate()
        .find(|(at, part)| parts[..*at].iter().any(|before| before.name == part.name))
    {
        Some((_, part)) => Err(format!("the part `{}` is named twice", part.name)),
        None => Ok(()),
    }
}

/// A name as an item's part holds it: what an ident input takes, without spaces (a space would
/// be lost or doubled when the value is split and trimmed).
fn is_a_part_name(text: &str) -> bool {
    is_a_name(text) && !text.contains(' ')
}

/// A name as a label: `due_on` is `Due on`.
fn sentence_case(name: &str) -> String {
    apply_filter("sentence", name).unwrap_or_else(|_| name.to_string())
}

fn empty_item_text() -> String {
    "There is an empty item: remove the extra comma.".to_string()
}

fn too_many_parts_text(written: &str) -> String {
    format!("\"{written}\" has too many parts.")
}

fn not_a_name_text(text: &str) -> String {
    format!("\"{text}\" is not a name: use letters, digits and _.")
}

/// `"dat" is not a kind: choose int, reference or text.`
fn not_a_choice_text(text: &str, label: &str, choices: &[Choice]) -> String {
    let names: Vec<&str> = choices.iter().map(Choice::short_name).collect();
    format!(
        "\"{text}\" is not {}: choose {}.",
        with_article(&lowercase_label(label)),
        one_of_text(&names)
    )
}

/// `a, b or c`.
fn one_of_text(names: &[&str]) -> String {
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        Some((last, _)) => last.to_string(),
        None => String::new(),
    }
}

/// A label inside a sentence: its first letter small, unless it starts a word in capitals
/// (`Kind` is `kind`, `URL` stays `URL`).
fn lowercase_label(label: &str) -> String {
    let mut letters = label.chars();
    match (letters.next(), letters.next()) {
        (Some(_), Some(second)) if second.is_uppercase() => label.to_string(),
        (Some(first), _) => format!("{}{}", first.to_lowercase(), &label[first.len_utf8()..]),
        (None, _) => String::new(),
    }
}

/// `a kind`, `an index`.
fn with_article(noun: &str) -> String {
    match noun.chars().next() {
        Some(first) if "aeiouAEIOU".contains(first) => format!("an {noun}"),
        _ => format!("a {noun}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::tables::read_tables;

    fn pattern() -> ItemPattern {
        ItemPattern::parse("{name}:{kind}:{target?}")
            .unwrap()
            .with_flag(ItemFlag::word("unique", "unique"))
            .unwrap()
    }

    fn kinds() -> (BTreeMap<String, String>, Tables) {
        let tables =
            read_tables("[kinds.text]\ncode = \"String\"\n[kinds.int]\ncode = \"i64\"\n").unwrap();
        (
            BTreeMap::from([("kind".to_string(), "kinds".to_string())]),
            tables,
        )
    }

    fn problems(text: &str) -> Vec<Option<String>> {
        let (keys_of, tables) = kinds();
        let keys = PartKeys {
            keys_of: &keys_of,
            tables: &tables,
        };
        pattern()
            .read_items(text, keys)
            .0
            .into_iter()
            .map(|read| read.problem)
            .collect()
    }

    #[test]
    fn a_pattern_reads_and_writes_back() {
        assert_eq!(pattern().written(), "{name}:{kind}:{target?}");
        assert_eq!(
            pattern().item_parts(),
            ["name", "kind", "target", "unique", "optional"]
        );
        assert!(ItemPattern::parse("{a?}:{b}").is_err());
        assert!(ItemPattern::parse("{optional}").is_err());
        assert!(ItemPattern::parse("name:{kind}").is_err());
        assert!(ItemPattern::parse("{a}:{a}").is_err());
        assert!(pattern().with_flag(ItemFlag::word("kind", "k")).is_err());
        assert!(
            pattern()
                .with_flag(ItemFlag::word("only", "unique"))
                .is_err()
        );
    }

    #[test]
    fn items_read_their_parts_and_flags() {
        let (keys_of, tables) = kinds();
        let keys = PartKeys {
            keys_of: &keys_of,
            tables: &tables,
        };
        let items = pattern()
            .read_items("name:text, price:int:x:unique ,notes:text?", keys)
            .items();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].part("target"), Some(""));
        assert_eq!(items[1].part("target"), Some("x"));
        assert!(items[1].flag("unique") && !items[1].flag(OPTIONAL));
        assert!(items[2].flag(OPTIONAL) && !items[0].flag(OPTIONAL));
        assert!(pattern().read_items(" ", keys).0.is_empty());
    }

    #[test]
    fn every_item_has_its_own_problem() {
        assert_eq!(
            problems("w:flaot,ok:int,a"),
            [
                Some("\"flaot\" is not a kind: choose int or text.".to_string()),
                None,
                Some("Choose a kind for \"a\".".to_string()),
            ]
        );
        assert_eq!(
            problems(":text")[0].as_deref(),
            Some("Give every row a name.")
        );
    }

    #[test]
    fn item_text_round_trips_every_list_fixture_item() {
        for written in [
            "title:text:unique",
            "owner:ref:people",
            "notes:text?",
            "price:int:x:unique",
            "title:text:unique?",
            "due:dat",
            "a",
            ":text",
            ":int:unique",
            "?",
            "a::x",
            "",
        ] {
            let item = pattern().item(written);
            assert_eq!(pattern().item_text(&item), written, "{written}");
        }
        let shape = ItemPattern::parse("{name}:{kind}:{extra?}").unwrap();
        for written in ["title:text:unique", "owner:ref:billing", "notes:text?"] {
            assert_eq!(shape.item_text(&shape.item(written)), written);
        }
    }

    #[test]
    fn item_text_leaves_off_the_empty_parts_at_the_end() {
        let item = pattern().item("title:text:");
        assert_eq!(pattern().item_text(&item), "title:text");
    }

    #[test]
    fn item_texts_splits_as_read_items_does() {
        let (keys_of, tables) = kinds();
        let keys = PartKeys {
            keys_of: &keys_of,
            tables: &tables,
        };
        for text in [
            "name:text, price:int:x:unique ,notes:text?",
            "a,,b",
            "a:text,",
            "w:flaot:x:y:z,ok:int",
            "",
            "  ",
        ] {
            let read = pattern().read_items(text, keys).items();
            let texts = pattern().item_texts(text);
            let read_again: Vec<ListItem> = texts.iter().map(|item| pattern().item(item)).collect();
            assert_eq!(read_again, read, "{text}");
        }
        assert_eq!(
            pattern().item_texts(" title:text, owner:ref ,,notes"),
            ["title:text", "owner:ref", "", "notes"]
        );
    }

    #[test]
    fn the_format_line_names_the_parts_and_flags() {
        assert_eq!(
            pattern().format_line(),
            "Write each as name:kind[:target][:unique][?], separated by commas."
        );
    }

    #[test]
    fn labels_go_small_inside_a_sentence() {
        assert_eq!(lowercase_label("Points to"), "points to");
        assert_eq!(lowercase_label("URL"), "URL");
        assert_eq!(with_article("index"), "an index");
    }
}
