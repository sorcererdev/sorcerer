//! Inputs: what a person typed (`--set command=cancel_table`), checked and completed in the
//! generator's order, then the derived names computed from them. An input that cannot be had
//! stops the generation with a sentence saying what to give ([`InputStop`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use globset::GlobBuilder;
use sorcerer_core::domain::name_forms::words_of;
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::domain::template_blocks::{Bindings, Datum};
use sorcerer_core::domain::templates::fill;

use crate::domain::generator::{Asked, Generator, Input, QueryValue};
use crate::domain::list_items::ListItem;
use crate::domain::picks::{Picked, name_of};
use crate::domain::proposed_tables::ProposedTables;
use crate::domain::tables::Tables;
use crate::domain::timestamp::Timestamp;

/// What the person gave, by input name, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Given(pub BTreeMap<String, String>);

impl Given {
    /// The given inputs from `name=value` pairs; a pair without `=` is returned as the error.
    ///
    /// Example: `["service=booking", "command=cancel_table"]` gives both inputs.
    pub fn from_pairs(pairs: &[String]) -> Result<Given, String> {
        pairs
            .iter()
            .map(|pair| {
                pair.split_once('=')
                    .map(|(name, value)| (name.trim().to_string(), value.trim().to_string()))
                    .ok_or_else(|| pair.clone())
            })
            .collect::<Result<_, _>>()
            .map(Given)
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }

    /// These inputs with the built-in `timestamp` set to this one, unless it was given already:
    /// `--set timestamp=…` wins, so a test or a re-run can fix it.
    ///
    /// Example: with nothing given and the timestamp 2026-11-22 12:00:00, `timestamp` is
    /// `20261122120000`.
    pub fn with_timestamp(&self, timestamp: Timestamp) -> Given {
        self.with_timestamp_text(&timestamp.text())
    }

    /// Whether the person gave the `timestamp` themselves, so spellbook issues none.
    pub fn has_timestamp(&self) -> bool {
        self.0.contains_key(TIMESTAMP)
    }

    /// These inputs with `timestamp` set to this text, unless it was given already.
    pub fn with_timestamp_text(&self, timestamp: &str) -> Given {
        self.with_unless_given(TIMESTAMP, timestamp)
    }

    /// These inputs with the built-in `project` read from the project's root folder, unless it
    /// was given already (see [`project_name_of`]).
    ///
    /// Example: with the root `/home/ada/my-app`, `project` is `my_app`.
    pub fn with_project_folder(&self, root: &Path) -> Given {
        self.with_unless_given(PROJECT, &project_name_of(root))
    }

    fn with_unless_given(&self, name: &str, value: &str) -> Given {
        let mut given = self.0.clone();
        given
            .entry(name.to_string())
            .or_insert_with(|| value.to_string());
        Given(given)
    }
}

/// The built-in input every generator may use without declaring it: the time the plan was made,
/// UTC, as `YYYYMMDDHHMMSS` (`20261122120000`), the way migration tools name their files, and
/// always later than the last one a generation in the project was applied with (see
/// [`Timestamp::next`]). A generator that declares its own `timestamp` input has that instead.
pub const TIMESTAMP: &str = "timestamp";

/// The built-in input that names the project: its root folder's name read as words, in snake
/// form (`sisyphus`; `my-app` and `my app` give `my_app`), and empty when those words do not make
/// a name (`2048`, which starts with a digit), so an input whose default is `{= project =}` asks
/// for its value instead. A generator that declares its own `project` input has that instead.
pub const PROJECT: &str = "project";

/// The value of the built-in `project` for a project whose root is this folder: its words in
/// snake form when they start with a letter, else empty.
///
/// Example: `/home/ada/sisyphus` gives `sisyphus`, `/tmp/My App 2` gives `my_app_2`, `/tmp/2048`
/// gives an empty text.
pub fn project_name_of(root: &Path) -> String {
    let folder = root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = words_of(&folder).join("_");
    let starts_with_a_letter = name.chars().next().is_some_and(|c| c.is_ascii_alphabetic());
    if starts_with_a_letter && is_a_name(&name) {
        name
    } else {
        String::new()
    }
}

/// The built-in values a generator does not declare as inputs, from what was given: `project`
/// always (empty when it was not given), `timestamp` when it was given. A default and every
/// template may use them.
fn built_ins_of(generator: &Generator, given: &Given) -> Vec<(String, String)> {
    let declared = |name: &str| generator.inputs.iter().any(|(input, _)| input == name);
    let project = (!declared(PROJECT)).then(|| {
        (
            PROJECT.to_string(),
            given.get(PROJECT).unwrap_or_default().to_string(),
        )
    });
    let timestamp = given
        .get(TIMESTAMP)
        .filter(|_| !declared(TIMESTAMP))
        .map(|timestamp| (TIMESTAMP.to_string(), timestamp.to_string()));
    project.into_iter().chain(timestamp).collect()
}

/// The yes-or-no facts about a root a one-line template, a `when_input` and an `asked_when`
/// read, each written `true` or `false`, after the root input's name: whether it is shared
/// (`root_shared`), whether it has a constructor (`root_has_constructor`) and an edit method
/// (`root_has_edit`).
pub const ROOT_FACTS: &[&str] = &["shared", "has_constructor", "has_edit"];

/// Every name a root input adds for one-line templates: its feature, its file (from the
/// project's root, with `/`), then its facts.
///
/// Example: for the root input `root`, `root_feature`, `root_file`, `root_shared`,
/// `root_has_constructor` and `root_has_edit`.
pub fn root_pair_names(root_input: &str) -> Vec<String> {
    let facts = ROOT_FACTS.iter().map(|fact| format!("{root_input}_{fact}"));
    [
        format!("{root_input}_feature"),
        format!("{root_input}_file"),
    ]
    .into_iter()
    .chain(facts)
    .collect()
}

/// A root by the names a one-line template reads it: the root's own name under the input's
/// name, then the names of [`root_pair_names`] (what a sequence's templates read too).
///
/// Example: for `root` and Workout's model, `root = Workout`, `root_feature = workouts`,
/// `root_file = src/features/workouts/domain/workout.rs`, `root_shared = false`, ….
pub fn root_pairs(root_input: &str, model: &Datum) -> Vec<(String, String)> {
    let name = text_part(model, "name").unwrap_or_default().to_string();
    std::iter::once((root_input.to_string(), name))
        .chain(root_pairs_of(root_input, model))
        .collect()
}

/// A root input's names for one-line templates and their values, from its model: the feature,
/// the file, then each fact as `true` or `false`.
///
/// Example: for `root = Workout` (one person's, with `new` and `edit`): `root_feature =
/// workouts`, `root_file = src/features/workouts/domain/workout.rs`, `root_shared = false`,
/// `root_has_constructor = true`, `root_has_edit = true`.
fn root_pairs_of(root_input: &str, model: &Datum) -> Vec<(String, String)> {
    let shared = matches!(part_of(model, "shared"), Some(Datum::Flag(true)));
    let constructor = part_of(model, "constructor").and_then(|found| text_part(found, "name"));
    let has_edit = text_part(model, "edit").is_some_and(|edit| !edit.is_empty());
    let facts = [
        shared,
        constructor.is_some_and(|name| !name.is_empty()),
        has_edit,
    ];
    let place = ["feature", "file"].map(|part| text_part(model, part).unwrap_or_default());
    let values = place
        .into_iter()
        .map(str::to_string)
        .chain(facts.iter().map(bool::to_string));
    root_pair_names(root_input)
        .into_iter()
        .zip(values)
        .collect()
}

/// The inputs resolved, then the derived names, in order: what a template may use. An ident is
/// kept as it was typed; a filter gives its other forms, so `CancelTable` and `cancel_table`
/// fill `{= command|snake =}` the same. A list input is kept as typed among them (so a one-line
/// template and `[[uses]] with` pass it on whole) and read into its items beside them. A root
/// input is kept as it was given (what a generation's record and `[[uses]] with` see), and its
/// model beside it: a template body sees the model, a one-line template the root's own name and
/// its feature (`root_feature`). A tables input is kept as the changes given, and its tables
/// beside it: a template body sees the tables, a one-line template the changes. A picks input
/// is kept as its comma text, and its ticked items beside it: a template body sees the items.
/// An input not asked (`asked_when`) is empty. While an `each` edit is made, `item` is the item:
/// its name in a one-line template, its record in a body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Values {
    entries: Vec<(String, String)>,
    inputs: usize,
    lists: Vec<(String, Vec<ListItem>)>,
    models: Vec<(String, Datum)>,
    /// Each root input's feature and facts, by their names (`root_feature`, `root_shared`, …).
    root_pairs: Vec<(String, String)>,
    layouts: Vec<(String, ProposedTables)>,
    tables: Tables,
    picks: Vec<(String, Picked)>,
    /// The inputs `asked_when` left out.
    unasked: Vec<String>,
    /// The item an `each` edit is being made for.
    item: Option<Datum>,
}

/// The name an `each` edit's item has in its path and its template.
pub const ITEM: &str = "item";

impl Values {
    /// Inputs resolved so far, in the generator's order.
    pub fn of_inputs(entries: Vec<(String, String)>) -> Values {
        let inputs = entries.len();
        Values {
            entries,
            inputs,
            ..Values::default()
        }
    }

    /// These values and one more input after them.
    pub fn with_input(mut self, name: &str, value: &str) -> Values {
        self.entries.push((name.to_string(), value.to_string()));
        self.inputs = self.entries.len();
        self
    }

    /// These values and a list input's items (its text is among the inputs already).
    pub fn with_list(mut self, name: &str, items: Vec<ListItem>) -> Values {
        self.lists.push((name.to_string(), items));
        self
    }

    /// These values and a root input's model, feature and facts (its name is among the inputs
    /// already).
    pub fn with_model(mut self, name: &str, model: Datum) -> Values {
        self.root_pairs.extend(root_pairs_of(name, &model));
        self.models.push((name.to_string(), model));
        self
    }

    /// These values and an input `asked_when` left out: empty, and marked not asked.
    pub fn with_unasked(self, name: &str) -> Values {
        let mut values = self.with_input(name, "");
        values.unasked.push(name.to_string());
        values
    }

    /// Whether an input was asked (`asked_when`); an input these values lack counts as asked.
    pub fn asked(&self, name: &str) -> Asked {
        match self.unasked.iter().any(|unasked| unasked == name) {
            true => Asked::No,
            false => Asked::Yes,
        }
    }

    /// These values and a picks input's ticked items (its text is among the inputs already).
    pub fn with_picks(mut self, name: &str, picked: Picked) -> Values {
        self.picks.push((name.to_string(), picked));
        self
    }

    /// What a picks input ticked and left out, by the input's name.
    pub fn picked(&self, name: &str) -> Option<&Picked> {
        self.picks
            .iter()
            .find(|(input, _)| input == name)
            .map(|(_, picked)| picked)
    }

    /// The items an `each` walks: a picks input's ticked items, or a list input's items.
    pub fn items_of(&self, name: &str) -> Vec<Datum> {
        if let Some(picked) = self.picked(name) {
            return picked.ticked.clone();
        }
        self.lists
            .iter()
            .find(|(input, _)| input == name)
            .map(|(_, items)| items.iter().map(ListItem::datum).collect())
            .unwrap_or_default()
    }

    /// These values with `item` bound to one item of an `each`.
    pub fn with_item(&self, item: Datum) -> Values {
        Values {
            item: Some(item),
            ..self.clone()
        }
    }

    /// A root input's model, by the input's name.
    pub fn model(&self, name: &str) -> Option<&Datum> {
        self.models
            .iter()
            .find(|(input, _)| input == name)
            .map(|(_, model)| model)
    }

    /// These values and a tables input's tables (its changes are among the inputs already).
    pub fn with_layout(mut self, name: &str, proposed: ProposedTables) -> Values {
        self.layouts.push((name.to_string(), proposed));
        self
    }

    /// The tables a tables input laid out, by the input's name.
    pub fn layout(&self, name: &str) -> Option<&ProposedTables> {
        self.layouts
            .iter()
            .find(|(input, _)| input == name)
            .map(|(_, proposed)| proposed)
    }

    /// These values and the lookup tables a template body may read.
    pub fn with_tables(self, tables: &Tables) -> Values {
        Values {
            tables: tables.clone(),
            ..self
        }
    }

    /// Everything a template body reads: every name as text, each list input as its items
    /// (each a record of its parts and its flags, `optional` among them), each root input as
    /// its model, each tables input as its tables, and each lookup table as a record of rows.
    ///
    /// Example: with `model = dish` and `fields = "name:text?"`, `model` is the text `dish` and
    /// `fields` a list of one record `{ name: "name", kind: "text", optional: yes }`; with
    /// `root = Workout`, `root` is the model whose `name` is `Workout`; with a tables input
    /// `tables` of it, `tables.root_table` is `workouts`.
    pub fn bindings(&self) -> Bindings {
        let tables = self.tables.datum();
        let lists = self.lists.iter().map(|(name, items)| {
            let items = items.iter().map(ListItem::datum).collect();
            (name.clone(), Datum::List(items))
        });
        let models = self.models.iter().cloned();
        let layouts = self
            .layouts
            .iter()
            .map(|(name, proposed)| (name.clone(), proposed.layout.datum()));
        let picks = self
            .picks
            .iter()
            .map(|(name, picked)| (name.clone(), Datum::List(picked.ticked.clone())));
        let item = self
            .item
            .iter()
            .map(|item| (ITEM.to_string(), item.clone()));
        tables
            .into_iter()
            .chain(Bindings::from_pairs(&self.pairs()).0)
            .chain(lists)
            .chain(models)
            .chain(layouts)
            .chain(picks)
            .chain(item)
            .fold(Bindings::default(), |bindings, (name, datum)| {
                bindings.with(&name, datum)
            })
    }

    /// Every name and value, as [`fill`] takes them for a one-line template (a path, a
    /// default, a derived name). A root input gives its root's own name, never the feature it
    /// was spelled with, so a path stays a path; its feature is a name of its own
    /// (`root_feature`), and so is each of its facts (`root_shared`, see [`ROOT_FACTS`]).
    ///
    /// Example: with `root = catalog::Exercise`, `peek/{= root|snake =}.txt` fills to
    /// `peek/exercise.txt`, and `src/features/{= root_feature =}/` to `src/features/catalog/`.
    pub fn pairs(&self) -> Vec<(&str, &str)> {
        let root_pairs = self
            .root_pairs
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()));
        let item = self.item.iter().map(|item| (ITEM, name_of(item)));
        self.entries
            .iter()
            .map(|(name, value)| {
                let written = self.root_name_of(name).unwrap_or(value.as_str());
                (name.as_str(), written)
            })
            .chain(root_pairs)
            .chain(item)
            .collect()
    }

    /// Every name and value as it was given, a root input with its feature when it was spelled
    /// with one (`catalog::Exercise`): what `[[uses]] with` passes on to another generator.
    pub fn given_pairs(&self) -> Vec<(&str, &str)> {
        self.entries
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect()
    }

    /// The root's own name in a root input's model; `None` for any other input.
    fn root_name_of(&self, input: &str) -> Option<&str> {
        let (_, model) = self.models.iter().find(|(name, _)| name == input)?;
        text_part(model, "name")
    }

    /// The inputs alone (not the derived names), by name: what a generation records.
    pub fn inputs(&self) -> BTreeMap<String, String> {
        self.entries[..self.inputs].iter().cloned().collect()
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, value)| value.as_str())
    }

    /// These values and the built-ins `project` and `timestamp` from what was given, each unless
    /// the generator declares an input of that name (then it is among the inputs already). They
    /// are not inputs: a generation's record leaves them out, as it does the derived names.
    pub fn with_built_ins(self, generator: &Generator, given: &Given) -> Values {
        let mut entries = self.entries;
        entries.extend(built_ins_of(generator, given));
        Values { entries, ..self }
    }

    /// An input's `default` filled over the built-ins and the inputs resolved so far; `None`
    /// when the input has no default or it fills to an empty text (the built-in `project` of a
    /// folder that is not a name), so the input is asked for as if it had none.
    ///
    /// Example: with `model = task` resolved, `default = "{= model|plural =}"` gives `tasks`.
    pub fn default_of(
        &self,
        generator: &Generator,
        given: &Given,
        name: &str,
        input: &Input,
    ) -> Result<Option<String>, InputStop> {
        let Some(template) = input.default.as_deref() else {
            return Ok(None);
        };
        let built_ins = built_ins_of(generator, given);
        let pairs: Vec<(&str, &str)> = built_ins
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .chain(self.pairs())
            .collect();
        let filled = fill(template, &pairs)
            .map_err(|why| InputStop::Template(format!("[inputs.{name}] default: {why}")))?;
        Ok((!filled.is_empty()).then_some(filled))
    }

    /// These values and the generator's `[derive]` names, each filled with everything before it.
    ///
    /// Example: with `command = cancel_table`, `Command = "{= command|pascal =}"` adds
    /// `Command = CancelTable`.
    pub fn with_derived(self, generator: &Generator) -> Result<Values, String> {
        generator
            .derive
            .iter()
            .try_fold(self, |values, (name, template)| {
                let value = fill(template, &values.pairs())
                    .map_err(|why| format!("[derive] {name}: {why}"))?;
                let mut entries = values.entries;
                entries.push((name.clone(), value));
                Ok(Values { entries, ..values })
            })
    }
}

/// A record's text part, such as a model's `name`.
fn text_part<'d>(record: &'d Datum, part: &str) -> Option<&'d str> {
    match part_of(record, part) {
        Some(Datum::Text(text)) => Some(text.as_str()),
        _ => None,
    }
}

/// A record's part of any sort.
fn part_of<'d>(record: &'d Datum, part: &str) -> Option<&'d Datum> {
    match record {
        Datum::Record(entries) => entries.get(part),
        _ => None,
    }
}

/// What an enum's query looked for when it found nothing: its glob and the paths it leaves out,
/// both filled with the inputs resolved before the enum, and those inputs. The hint under the
/// stop names the generators that could make such a file, with these inputs already given.
///
/// Example: `port` in `--set feature=progress` looked for `src/features/progress/ports/*.rs`,
/// leaving out `src/features/progress/ports/mod.rs`, with `feature = progress` known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmptyQuery {
    pub glob: String,
    pub exclude: Vec<String>,
    pub known: BTreeMap<String, String>,
}

/// Why the inputs could not all be had.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputStop {
    /// Nobody gave it (or it was given empty), and the project does not decide it: the
    /// input's label, and its choices when it is an enum.
    Missing {
        input: String,
        label: String,
        choices: Vec<String>,
    },
    /// The value given is not one the project offers.
    NotAChoice {
        input: String,
        given: String,
        choices: Vec<String>,
    },
    /// The query behind an enum found nothing in the project: no path matches its glob.
    NoChoices { input: String, query: EmptyQuery },
    /// An ident that is not a name.
    NotAName { input: String, given: String },
    /// The first item of a list input with a problem, and that problem as a sentence in the
    /// form's words (`Choose a kind for "date".`). A part naming something that does not exist
    /// yet is one of these.
    BadItem { input: String, why: String },
    /// A root input names no aggregate: no root has the name, or the file that holds it is not
    /// read as an aggregate. `why` says which, as a sentence.
    RootNotRead { input: String, why: String },
    /// A root input names a root two features have: each spelling names one, and `why` says
    /// so as a sentence.
    AmbiguousRoot {
        input: String,
        spellings: Vec<String>,
        why: String,
    },
    /// A tables input's tables cannot be laid out: its changes do not read, or the rules or a
    /// change stop (a reference to a root with no repository, a name used twice). `why` is the
    /// sentence; `fix` says whether another value of the input can mend it.
    Layout {
        input: String,
        why: String,
        fix: LayoutFix,
    },
    /// A template over the inputs did not fill (a query's glob, a derived name).
    Template(String),
}

/// Who can mend a stop on a tables input: another value of it (a change that names no row, a
/// name used twice), or only the project (a reference to a root with no repository yet, a model
/// the rules cannot lay out), where offering `--set tables=…` would help nobody.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutFix {
    AnotherValue,
    TheProject,
}

impl InputStop {
    /// The input it is about, when there is one.
    pub fn input(&self) -> Option<&str> {
        match self {
            InputStop::Missing { input, .. }
            | InputStop::NotAChoice { input, .. }
            | InputStop::NoChoices { input, .. }
            | InputStop::NotAName { input, .. }
            | InputStop::BadItem { input, .. }
            | InputStop::RootNotRead { input, .. }
            | InputStop::AmbiguousRoot { input, .. }
            | InputStop::Layout { input, .. } => Some(input),
            InputStop::Template(_) => None,
        }
    }

    /// The values the person may choose from, when the input is an enum.
    pub fn choices(&self) -> &[String] {
        match self {
            InputStop::Missing { choices, .. } | InputStop::NotAChoice { choices, .. } => choices,
            InputStop::AmbiguousRoot { spellings, .. } => spellings,
            _ => &[],
        }
    }
}

/// The stop as one sentence.
///
/// It is also the problem a form shows beside the input, so the window and the plan say the same.
///
/// Example: `Service is missing` (the input's label); for an enum whose query finds nothing,
/// `port: nothing matches src/features/progress/ports/*.rs`.
pub fn input_stop_text(stop: &InputStop) -> String {
    match stop {
        InputStop::Missing { label, .. } => format!("{label} is missing"),
        InputStop::NotAChoice {
            input,
            given,
            choices,
        } => format!("{input}: \"{given}\" is not one of: {}", choices.join(", ")),
        InputStop::NoChoices { input, query } => {
            format!("{input}: nothing matches {}", query.glob)
        }
        InputStop::NotAName { input, given } => {
            format!("{input}: \"{given}\" is not a name (letters, digits, _, - and spaces)")
        }
        InputStop::BadItem { why, .. } => why.clone(),
        InputStop::RootNotRead { input, why } => format!("{input}: {why}"),
        InputStop::AmbiguousRoot { why, .. } => why.clone(),
        InputStop::Layout { why, .. } => why.clone(),
        InputStop::Template(why) => why.clone(),
    }
}

/// Whether a value given for an ident is a name: some words, and only letters, digits, `_`,
/// `-` and spaces.
pub fn is_a_name(value: &str) -> bool {
    !words_of(value).iter().all(String::is_empty)
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ' '))
}

/// The values a query finds among the project's files: every file, and every folder holding
/// one, whose path matches the glob and none of the `exclude` globs, read as the query says,
/// sorted and each once. In the globs `*` stays inside one folder and `**` crosses folders.
///
/// Example: with `src/bistro/main.py` among the files, `src/*/main.py` read as the parent folder
/// gives `["bistro"]`; `src/bistro/*/models` matches the folder `src/bistro/booking/models`.
/// With `src/ports/*.rs` and the exclude `src/ports/mod.rs`, a file `mod.rs` is not a match.
pub fn query_choices(
    files: &[PathBuf],
    glob: &str,
    exclude: &[String],
    value: QueryValue,
) -> Result<Vec<String>, String> {
    let mut found: Vec<String> = query_matches(files, glob, exclude)?
        .into_iter()
        .map(|path| value_of(path, value))
        .collect();
    found.sort();
    found.dedup();
    Ok(found)
}

/// The choice of a query whose match holds the path `here`: the folder a value is read from
/// (the parent folder for `parent folder`, the match itself otherwise) is `here` or lies above
/// it. `None` when no match holds it.
///
/// Example: with `src/f/*/routes.py` read as the parent folder, `here = src/f/billing/models.py`
/// is held by the match `src/f/billing/routes.py`, so the choice is `billing`.
pub fn query_choice_holding(
    files: &[PathBuf],
    glob: &str,
    exclude: &[String],
    value: QueryValue,
    here: &Path,
) -> Result<Option<String>, String> {
    let holder = |path: &Path| match value {
        QueryValue::ParentFolder => path.parent().map(Path::to_path_buf),
        QueryValue::Stem | QueryValue::Path => Some(path.to_path_buf()),
    };
    Ok(query_matches(files, glob, exclude)?
        .into_iter()
        .find(|path| holder(path).is_some_and(|folder| here.starts_with(folder)))
        .map(|path| value_of(path, value)))
}

/// Every file, and every folder above one, matching the glob and none of the `exclude` globs.
fn query_matches<'f>(
    files: &'f [PathBuf],
    glob: &str,
    exclude: &[String],
) -> Result<Vec<&'f Path>, String> {
    let matcher = matcher_of(glob)?;
    let excluded = exclude
        .iter()
        .map(|pattern| matcher_of(pattern))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(files
        .iter()
        .flat_map(|file| file.ancestors().filter(|path| !path.as_os_str().is_empty()))
        .filter(|path| matcher.is_match(path))
        .filter(|path| !excluded.iter().any(|skip| skip.is_match(path)))
        .collect())
}

/// A matcher for a glob over project paths, where `*` stays inside one folder.
pub(crate) fn matcher_of(glob: &str) -> Result<globset::GlobMatcher, String> {
    GlobBuilder::new(glob)
        .literal_separator(true)
        .build()
        .map(|glob| glob.compile_matcher())
        .map_err(|e| format!("the glob `{glob}`: {e}"))
}

fn value_of(path: &Path, value: QueryValue) -> String {
    let name_of = |part: Option<&std::ffi::OsStr>| {
        part.map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    match value {
        QueryValue::ParentFolder => name_of(path.parent().and_then(Path::file_name)),
        QueryValue::Stem => name_of(path.file_stem()),
        QueryValue::Path => forward_slashes(path),
    }
}
