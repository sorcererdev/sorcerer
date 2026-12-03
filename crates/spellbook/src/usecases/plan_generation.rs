//! A generation planned: every file's path and text, every change to a file that is there, every
//! hole, checked (paths, existing files, anchors, parsing) before anything is written.

use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;

use regex::Regex;
use sorcerer_core::domain::facts::parse_errors_of;
use sorcerer_core::domain::fences::{Fences, is_in_sorcerer_dir};
use sorcerer_core::domain::language::Loaded;
use sorcerer_core::domain::template_blocks::{Node, holes_in, parse_body};
use sorcerer_core::domain::templates::fill;
use sorcerer_core::ports::view::CodebaseView;

use crate::domain::anchor::{Anchor, Resolution, resolution_text};
use crate::domain::change::{TextChange, apply_changes, change_at, with_line_ending};
use crate::domain::generator::{Edit, EditBody, Generator, OnExists, OnMissing, Use, UseOrder};
use crate::domain::hole_values::holes_stood_in;
use crate::domain::holes::{Hole, HoleAt, HoleBook, HolePlace};
use crate::domain::holes_table::placeholder;
use crate::domain::inputs::{Given, ITEM, TIMESTAMP, Values};
use crate::domain::plan::{
    Applied, FileStatus, Plan, PlanStop, PlannedFile, line_count, plan_id, relative_path,
};
use crate::domain::refusals::sentences_of;
use crate::domain::region::DeclaredRegions;
use crate::domain::template::{Rendered, render};
use crate::domain::timestamp::Timestamp;
use crate::ports::anchors::Anchors;
use crate::ports::clock::Clock;
use crate::ports::generators::Generators;
use crate::ports::grammars::Grammars;
use crate::ports::issued_timestamps::IssuedTimestamps;
use crate::ports::records::Records;
use crate::ports::shapes::Shapes;
use crate::usecases::choices_for::{InputSources, Resolved, resolve_inputs};
use crate::usecases::owned_writing::{
    comment_marks_of, is_spellbooks, owned_files_in, owned_files_planned, owned_mark, owned_text,
};
use crate::usecases::planned_view::PlannedView;
use crate::usecases::record_step::{ThisStep, record_edits};
use crate::usecases::sync_regions::refresh_regions;

/// What planning reads: the project's files, its grammars and anchors, its fences and the clock.
#[derive(Clone, Copy)]
pub struct PlanDeps<'a> {
    pub view: &'a dyn CodebaseView,
    /// The project's root folder, whose name is the built-in `project`.
    pub project_root: &'a Path,
    pub grammars: &'a dyn Grammars,
    pub anchors: &'a dyn Anchors,
    /// The shape of a file's types, which a root input reads to find the aggregates.
    pub shapes: &'a dyn Shapes,
    /// The aggregates' records, which seed a tables input and which the plan rewrites.
    pub records: &'a dyn Records,
    /// Where a `[[uses]]` finds the generator it plans.
    pub generators: &'a dyn Generators,
    pub fences: &'a Fences,
    pub clock: &'a dyn Clock,
    /// The last `timestamp` a generation was applied with, so the next one is later.
    pub timestamps: &'a dyn IssuedTimestamps,
    /// The owned regions every plan refreshes at its end.
    pub regions: &'a DeclaredRegions,
}

impl<'a> PlanDeps<'a> {
    /// These deps reading the project through `view` (the project as a plan so far leaves it).
    fn over<'v>(&self, view: &'v PlannedView<'_>) -> PlanDeps<'v>
    where
        'a: 'v,
    {
        PlanDeps {
            view,
            project_root: self.project_root,
            grammars: self.grammars,
            anchors: self.anchors,
            shapes: self.shapes,
            records: self.records,
            generators: self.generators,
            fences: self.fences,
            clock: self.clock,
            timestamps: self.timestamps,
            regions: self.regions,
        }
    }

    /// Where the inputs read the project: the view these deps read, and their shapes.
    pub fn input_sources(&self) -> InputSources<'_> {
        InputSources::new(self.view, self.shapes, self.records)
    }

    /// The `timestamp` a plan made now gets: the clock's time, or one second past the last one
    /// issued when the clock has not moved past it (see [`Timestamp::next`]).
    pub fn timestamp_to_issue(&self) -> Timestamp {
        Timestamp::next(self.timestamps.last(), self.clock.now())
    }
}

/// Plans a generation: its edits (see [`plan_edits`]), then every owned region refreshed over
/// the project as the plan would leave it, in the same plan. Nothing is written.
///
/// Example: in bistro-rs with the `modules` region set up, `command` with
/// `command=cancel_table` plans `cancel_table.rs` and changes `src/booking/commands/mod.rs`
/// (region modules: +1 −0).
pub fn plan_generation(
    deps: &PlanDeps,
    generator: &Generator,
    given: &Given,
) -> Result<Plan, PlanStop> {
    let plan = plan_edits(deps, generator, given)?;
    refresh_regions(deps, plan)
}

/// Plans a generation's edits, regions left alone: the inputs resolved (the built-in
/// `timestamp` issued unless given, see [`PlanDeps::timestamp_to_issue`], and `project` read
/// from the root folder), each edit's path and text rendered (placeholders
/// from the language of the file's own path), each path kept inside the project and off the
/// fences, an existing file skipped or the plan stopped as the edit says, each insert placed by
/// its phrase (or left out when its `unless` holds), every `[[uses]]` planned after it, and every
/// new or changed file a language covers parsed. The plan's notes are the generator's `[notes]
/// after`, then those of each `[[uses]]`, each line once. A generator with inserts whose every
/// edit is in place already is `NothingToDo`.
///
/// Example: in bistro, `command` with `command=cancel_table` plans `__init__.py` (skipped: it is
/// there), `cancel_table.py` and `cancel_table__test.py`, and the holes `field`, `type` and
/// `handle` with placeholders in the code.
pub fn plan_edits(deps: &PlanDeps, generator: &Generator, given: &Given) -> Result<Plan, PlanStop> {
    let issued_timestamp = (!given.has_timestamp()).then(|| deps.timestamp_to_issue());
    let given = issued_timestamp
        .map_or_else(|| given.clone(), |issued| given.with_timestamp(issued))
        .with_project_folder(deps.project_root);
    let sources = deps.input_sources();
    let values = match resolve_inputs(&sources, generator, &given) {
        Resolved::Ready(values) => values,
        Resolved::Stop(stop) => return Err(PlanStop::Input(stop)),
    };
    refuse_what_it_does_not_write(generator, &values)?;
    let planned = with_uses(deps, generator, &values)?;
    let nothing_new = planned
        .files
        .iter()
        .all(PlannedFile::leaves_the_code_as_it_is);
    if (has_inserts(generator) || !generator.uses.is_empty()) && nothing_new {
        return Err(PlanStop::NothingToDo(Applied::Generation));
    }
    let step = ThisStep {
        generator,
        at: deps.clock.now().to_rfc3339(),
        created: planned.created(),
    };
    let records = record_edits(&sources, &values, &step, &planned.files)?;
    let planned = planned.with_records(records);
    let inputs = values.inputs();
    Ok(Plan {
        id: plan_id(&generator.id, &inputs, &deps.clock.now().to_rfc3339()),
        generator: generator.id.clone(),
        inputs,
        files: planned.files,
        holes: planned.holes,
        fix: None,
        notes: planned.notes,
        issued_timestamp,
    })
}

/// Each of the generator's `[[refuse]]`s rendered over the values; when any holds, the plan
/// stops with every sentence said, before anything is planned.
///
/// Example: Persistence over a Workout whose `Load::Added` holds a list stops with the pack's
/// sentence for a table under an enum's variant.
pub fn refuse_what_it_does_not_write(
    generator: &Generator,
    values: &Values,
) -> Result<(), PlanStop> {
    let rendered = generator
        .refusals
        .iter()
        .map(|refusal| {
            render(&refusal.template(), values, &generator.holes, &|_, _, _| {
                Err(hole_in_a_refusal_text())
            })
            .map(|rendered| rendered.text)
            .map_err(|why| PlanStop::Template(format!("{}: {why}", generator.id)))
        })
        .collect::<Result<Vec<String>, PlanStop>>()?;
    match sentences_of(&rendered) {
        sentences if sentences.is_empty() => Ok(()),
        sentences => Err(PlanStop::Refused {
            generator: generator.name.clone(),
            sentences,
        }),
    }
}

/// Never said in practice: a refusal with a hole is refused when the generator loads.
fn hole_in_a_refusal_text() -> String {
    "a refusal has a hole, and a refusal is said, not filled".to_string()
}

/// The generator's own edits and its `[[uses]]`, in order: (1) the uses with `first = true`, so
/// the own edits may insert into the files they create; (2) the own edits, over the project as
/// those uses leave it; (3) the other uses, over the project as everything before leaves it. The
/// generator's notes come before those of its uses.
///
/// Example: a `crud` whose `feature` use is first plans `src/features/projects/routes.rs`, then
/// inserts its routes into that planned file.
fn with_uses(
    deps: &PlanDeps,
    generator: &Generator,
    values: &Values,
) -> Result<PlanSoFar, PlanStop> {
    let uses_in = |order: UseOrder| {
        generator
            .uses
            .iter()
            .filter(move |used| used.order == order)
    };
    let before = uses_in(UseOrder::BeforeOwnEdits)
        .try_fold(PlanSoFar::default(), |so_far, used| {
            with_used(deps, values, so_far, used)
        })?;
    let view = before.view_over(deps.view);
    let own = own_edits(&deps.over(&view), generator, values)?;
    let notes_of_uses = before.notes.clone();
    let with_own = PlanSoFar {
        notes: own.notes,
        ..before.with_files_of(own.files, own.holes)
    }
    .with_notes(notes_of_uses);
    uses_in(UseOrder::AfterOwnEdits).try_fold(with_own, |so_far, used| {
        with_used(deps, values, so_far, used)
    })
}

/// What a plan holds while its `[[uses]]` and the generator's own edits are planned.
#[derive(Default)]
struct PlanSoFar {
    files: Vec<PlannedFile>,
    holes: Vec<Hole>,
    notes: Vec<String>,
}

impl PlanSoFar {
    /// The project as the plan so far leaves it: its new and changed files laid over `project`.
    fn view_over<'v>(&self, project: &'v dyn CodebaseView) -> PlannedView<'v> {
        let planned = self
            .files
            .iter()
            .filter(|file| matches!(file.status, FileStatus::New | FileStatus::Changed))
            .map(|file| (file.path.clone(), file.text.clone()))
            .collect();
        PlannedView::new(project, planned)
    }

    /// The plan so far with a later plan's files and holes, made over it: a new file appended, a
    /// file planned already and changed again kept as one file (new with the later text, or one
    /// change from the disk's text), a file the later plan only skips or leaves alone ignored.
    /// The holes planned already in a file changed again move with the lines the later plan
    /// put above them.
    ///
    /// Example: a first use creates `routes.py` with a hole on line 3, and the own edits insert
    /// one import after line 1; the hole is on line 4.
    fn with_files_of(self, later: Vec<PlannedFile>, holes: Vec<Hole>) -> PlanSoFar {
        let PlanSoFar {
            mut files,
            holes: mut all_holes,
            notes,
        } = self;
        for file in later {
            match files.iter().position(|known| known.path == file.path) {
                Some(at) if file.status == FileStatus::Changed => {
                    all_holes = holes_moved_by(all_holes, &file.path, &file.changes);
                    let known = &files[at];
                    files[at] = match known.status {
                        FileStatus::New => PlannedFile::new_file(file.path, file.text),
                        FileStatus::Changed => {
                            PlannedFile::changed(file.path, known.before.clone(), file.text)
                        }
                        FileStatus::Skipped | FileStatus::Unchanged => file,
                    };
                }
                Some(_) => {}
                None => files.push(file),
            }
        }
        all_holes.extend(holes);
        PlanSoFar {
            files,
            holes: all_holes,
            notes,
        }
    }

    /// The paths of the files the plan so far creates, but the aggregate records.
    fn created(&self) -> Vec<String> {
        self.files
            .iter()
            .filter(|file| file.status == FileStatus::New && !file.is_spellbooks_own())
            .map(|file| file.path.clone())
            .collect()
    }

    /// The plan so far with these records, each in place of any file at its path (a `[[uses]]`
    /// over the same root planned its record before the generator's own, and the generator's
    /// record carries that one's steps).
    fn with_records(self, records: Vec<PlannedFile>) -> PlanSoFar {
        let replaced = |file: &PlannedFile| records.iter().any(|record| record.path == file.path);
        let kept: Vec<PlannedFile> = self.files.into_iter().filter(|f| !replaced(f)).collect();
        let files = kept.into_iter().chain(records).collect();
        PlanSoFar { files, ..self }
    }

    /// These notes and then `more`, each line once, in the order first seen.
    fn with_notes(mut self, more: Vec<String>) -> PlanSoFar {
        for note in more {
            if !self.notes.contains(&note) {
                self.notes.push(note);
            }
        }
        self
    }
}

/// The holes with each place in the file at `path` moved by the lines `changes` (made to that
/// file's text as planned so far) add or remove above it. A place inside a replaced range stays.
///
/// Example: a place on line 3 and one change inserting 2 lines before row 1 (line 2): line 5.
fn holes_moved_by(holes: Vec<Hole>, path: &str, changes: &[TextChange]) -> Vec<Hole> {
    let moved = |line: u32| {
        let row = line.saturating_sub(1) as usize;
        let shift: i64 = changes
            .iter()
            .filter(|change| change.to_row <= row)
            .map(|change| rows_of(&change.new) - (change.to_row - change.from_row) as i64)
            .sum();
        u32::try_from(i64::from(line) + shift).unwrap_or(line)
    };
    holes
        .into_iter()
        .map(|hole| Hole {
            places: hole
                .places
                .into_iter()
                .map(|place| {
                    if place.file == path {
                        HolePlace {
                            line: moved(place.line),
                            ..place
                        }
                    } else {
                        place
                    }
                })
                .collect(),
            ..hole
        })
        .collect()
}

/// How many lines a change's new text holds.
fn rows_of(text: &str) -> i64 {
    text.split_inclusive('\n').count() as i64
}

/// The generator's own edits planned (see [`edits_to_make`]), their holes counted, its notes
/// filled.
fn own_edits(
    deps: &PlanDeps,
    generator: &Generator,
    values: &Values,
) -> Result<PlanSoFar, PlanStop> {
    let (drafts, each_files) = edits_to_make(generator, values).into_iter().try_fold(
        (Vec::new(), Vec::new()),
        |(drafts, each_files), made| {
            let each_files = with_each_file(deps, each_files, &made)?;
            let drafts = draft_edit(
                deps,
                generator,
                &made.values,
                drafts,
                made.number,
                made.edit,
            )?;
            Ok::<_, PlanStop>((drafts, each_files))
        },
    )?;
    let drafts: Vec<Draft> = drafts.into_iter().map(Draft::finished).collect();
    let holes = drafts
        .iter()
        .try_fold(HoleBook::default(), |book, draft| {
            // A file an `each` writes keeps its holes to itself: the same name in two items'
            // files is two holes, each filled for its own item.
            match each_files
                .iter()
                .any(|written| written.path == draft.file.path)
            {
                true => book.with_file_alone(&draft.file.path, &draft.holes),
                false => book.with_file(&draft.file.path, &draft.holes),
            }
        })
        .map_err(PlanStop::Template)?
        .holes();
    let notes = generator
        .notes_after
        .iter()
        .map(|note| fill(note, &values.pairs()).map_err(PlanStop::Template))
        .collect::<Result<Vec<_>, _>>()?;
    let owned_list = owned_files_planned(deps.view, generator, values, &owned_paths(&drafts))?;
    let none_yet = PlanSoFar {
        files: drafts
            .into_iter()
            .map(|draft| draft.file)
            .chain(owned_list)
            .collect(),
        holes,
        notes: Vec::new(),
    };
    Ok(none_yet.with_notes(notes))
}

/// The paths of the owned files the drafts write, new or again.
fn owned_paths(drafts: &[Draft]) -> Vec<String> {
    drafts
        .iter()
        .filter(|draft| draft.file.owned.is_some())
        .map(|draft| draft.file.path.clone())
        .collect()
}

/// One edit to make, by its number in the file, with the values it is made with: the
/// generator's, or those with `item` bound for one item of an `each`.
struct EditToMake<'g> {
    number: usize,
    edit: &'g Edit,
    values: Cow<'g, Values>,
}

/// One file an `each` edit writes: its path as the plan keeps it, the edit and the item.
struct EachFile {
    path: String,
    number: usize,
    item: String,
}

/// The files `each` edits write so far, with this edit's when it is one. Two items of one edit
/// writing one path stop the plan, naming both: one of them would get no file and pass as made.
///
/// Example: `methods: log_set and logSet both write verbs/workouts/log_set.txt`.
fn with_each_file(
    deps: &PlanDeps,
    mut each_files: Vec<EachFile>,
    made: &EditToMake<'_>,
) -> Result<Vec<EachFile>, PlanStop> {
    let Some(input) = made.edit.each() else {
        return Ok(each_files);
    };
    let path = kept_path(deps.fences, made.edit.path(), &made.values)?;
    let item = made
        .values
        .pairs()
        .into_iter()
        .find(|(name, _)| *name == ITEM)
        .map(|(_, name)| name.to_string())
        .unwrap_or_default();
    if let Some(first) = each_files
        .iter()
        .find(|written| written.number == made.number && written.path == path)
    {
        return Err(PlanStop::Template(same_path_text(
            input,
            &first.item,
            &item,
            &path,
        )));
    }
    each_files.push(EachFile {
        path,
        number: made.number,
        item,
    });
    Ok(each_files)
}

fn same_path_text(input: &str, first: &str, second: &str, path: &str) -> String {
    format!("{input}: {first} and {second} both write {path}")
}

/// The generator's edits in the file's order: an edit whose `when_input` does not hold is left
/// out, and an `each` edit is made once per item of its input, in the model's order.
///
/// Example: `verbs` over Workout with `methods = "log_set,add_entry"` makes `find.txt`,
/// `create.txt` (Workout has a constructor), then `add_entry.txt` and `log_set.txt`.
fn edits_to_make<'g>(generator: &'g Generator, values: &'g Values) -> Vec<EditToMake<'g>> {
    let pairs = values.pairs();
    generator
        .edits
        .iter()
        .enumerate()
        .filter(|(_, edit)| edit.when_input().holds(&pairs))
        .flat_map(|(at, edit)| match edit.each() {
            Some(input) => values
                .items_of(input)
                .into_iter()
                .map(|item| EditToMake {
                    number: at + 1,
                    edit,
                    values: Cow::Owned(values.with_item(item)),
                })
                .collect(),
            None => vec![EditToMake {
                number: at + 1,
                edit,
                values: Cow::Borrowed(values),
            }],
        })
        .collect()
}

/// The plan so far with one `[[uses]]` planned over it, over a view of the project with the
/// plan so far laid on it: skipped when its `unless` path exists (on disk, or among the files
/// planned so far); else the used plan's files merged in (see [`PlanSoFar::with_files_of`]),
/// its holes and notes appended. The used generator gets this generator's `timestamp`, so a
/// chain names its files with one time. A used generator with nothing to do adds nothing.
fn with_used(
    deps: &PlanDeps,
    values: &Values,
    so_far: PlanSoFar,
    used: &Use,
) -> Result<PlanSoFar, PlanStop> {
    if already_there(deps, values, &so_far, used)? {
        return Ok(so_far);
    }
    let generator = match deps.generators.named(&used.generator) {
        Some(Ok(generator)) => generator,
        Some(Err(problem)) => return Err(PlanStop::Generator(problem.to_string())),
        None => {
            return Err(PlanStop::Generator(format!(
                "the project has no generator `{}`",
                used.generator
            )));
        }
    };
    let given = used
        .with
        .iter()
        .map(|(name, template)| Ok((name.clone(), fill(template, &values.given_pairs())?)))
        .collect::<Result<_, String>>()
        .map(Given)
        .map_err(PlanStop::Template)?;
    let given = match values.get(TIMESTAMP) {
        Some(timestamp) => given.with_timestamp_text(timestamp),
        None => given,
    };
    let view = so_far.view_over(deps.view);
    let plan = match plan_edits(&deps.over(&view), &generator, &given) {
        Ok(plan) => plan,
        Err(PlanStop::NothingToDo(_)) => return Ok(so_far),
        Err(stop) => return Err(stop),
    };
    Ok(so_far
        .with_files_of(plan.files, plan.holes)
        .with_notes(plan.notes))
}

/// Whether a use's `unless` path is there already: on disk, or written or changed by the plan
/// so far (a folder is there when a planned file lies under it).
///
/// Example: `unless = { exists = "src/features/{= feature|snake =}" }` with `feature = Projects`
/// holds when `src/features/projects/mod.rs` is on disk or planned.
fn already_there(
    deps: &PlanDeps,
    values: &Values,
    so_far: &PlanSoFar,
    used: &Use,
) -> Result<bool, PlanStop> {
    let Some(template) = &used.unless_exists else {
        return Ok(false);
    };
    let path = fill(template, &values.pairs()).map_err(PlanStop::Template)?;
    let path = path.trim_end_matches('/');
    let under = format!("{path}/");
    let planned = so_far
        .files
        .iter()
        .filter(|file| matches!(file.status, FileStatus::New | FileStatus::Changed))
        .any(|file| file.path == path || file.path.starts_with(&under));
    Ok(planned || deps.view.exists(Path::new(path)))
}

/// One planned file and the holes it holds.
struct Draft {
    file: PlannedFile,
    holes: Vec<HoleAt>,
}

impl Draft {
    /// A file that is there, read for an insert: unchanged until an insert lands.
    fn read(path: String, text: String) -> Draft {
        let mut file = PlannedFile::left(path, FileStatus::Unchanged);
        file.before = text.clone();
        file.text = text;
        Draft {
            file,
            holes: Vec::new(),
        }
    }

    /// A read file with its changes and diff worked out, or left unchanged.
    fn finished(self) -> Draft {
        if self.file.status != FileStatus::Changed {
            return self;
        }
        let owned = self.file.owned;
        let changed = PlannedFile::changed(self.file.path, self.file.before, self.file.text);
        Draft {
            file: PlannedFile { owned, ..changed },
            holes: self.holes,
        }
    }
}

fn has_inserts(generator: &Generator) -> bool {
    generator
        .edits
        .iter()
        .any(|edit| matches!(edit, Edit::Insert { .. }))
}

/// The drafts with one more edit planned: a new file, or lines put in a file.
fn draft_edit(
    deps: &PlanDeps,
    generator: &Generator,
    values: &Values,
    mut drafts: Vec<Draft>,
    number: usize,
    edit: &Edit,
) -> Result<Vec<Draft>, PlanStop> {
    match edit {
        Edit::Create { .. } => drafts.push(draft_file(deps, generator, values, edit)?),
        Edit::Insert { .. } => {
            let insert = Insert {
                deps,
                generator,
                values,
                number,
                edit,
            };
            insert.land_in(&mut drafts)?;
        }
    }
    Ok(drafts)
}

/// One `insert` edit being planned.
struct Insert<'a> {
    deps: &'a PlanDeps<'a>,
    generator: &'a Generator,
    values: &'a Values,
    number: usize,
    edit: &'a Edit,
}

impl Insert<'_> {
    /// Puts the edit's lines in its file's draft: (1) the file, as planned so far or as it is on
    /// disk; (2) skipped when `when` does not resolve or `unless` holds; (3) the body rendered;
    /// (4) the place, the first phrase of `at` that resolves for that text; (5) the body placed,
    /// its holes counted on the file's lines; (6) the file still parses.
    fn land_in(&self, drafts: &mut Vec<Draft>) -> Result<(), PlanStop> {
        let Edit::Insert {
            file,
            at,
            unless,
            when,
            on_missing,
            ..
        } = self.edit
        else {
            return Ok(());
        };
        let path = kept_path(self.deps.fences, file, self.values)?;
        let Some(index) = self.draft_of(drafts, &path, *on_missing)? else {
            return Ok(());
        };
        let text = drafts[index].file.text.clone();
        if !self.wanted(&path, &text, when.as_deref(), unless.as_deref())? {
            return Ok(());
        }
        let language = self
            .deps
            .grammars
            .for_path(Path::new(&path))
            .map_err(|e| PlanStop::Template(format!("{path}: {e}")))?;
        let template = match self.edit.body() {
            EditBody::Text(text) => text.as_str(),
            EditBody::Template(name) => &self.generator.templates[name],
            // reading the generator refuses `copy` in an insert
            EditBody::Copy(_) => return Err(self.stop(&path, "copy goes with create".into())),
        };
        let rendered = render_in_language(
            self.generator,
            self.values,
            template,
            &path,
            language.as_deref(),
        )?;
        let Some(place) = self.place(&path, &text, &rendered.text, at, *on_missing)? else {
            return Ok(());
        };
        let change = change_at(&text, &place, &rendered.text);
        let changed = apply_changes(&text, std::slice::from_ref(&change))
            .map_err(|why| self.stop(&path, why))?;
        if let Some(loaded) = &language {
            self.refuse_a_new_parse_error(loaded, &text, &changed, &path)?;
        }
        let draft = &mut drafts[index];
        let shift = line_count(&change.new) as i64 - (change.to_row - change.from_row) as i64;
        for hole in &mut draft.holes {
            if hole.line as usize > change.to_row {
                hole.line = u32::try_from(hole.line as i64 + shift).unwrap_or(hole.line);
            }
        }
        let first_line = u32::try_from(change.from_row).unwrap_or(u32::MAX);
        draft
            .holes
            .extend(rendered.holes.into_iter().map(|mut hole| {
                hole.line += first_line;
                hole
            }));
        if draft.file.status == FileStatus::Unchanged {
            draft.file.status = FileStatus::Changed;
        }
        draft.file.text = changed;
        Ok(())
    }

    /// The draft of the file the edit changes: one planned already, or the file read now. `None`
    /// when the file is not there and the edit says `on_missing = "skip"`.
    fn draft_of(
        &self,
        drafts: &mut Vec<Draft>,
        path: &str,
        on_missing: OnMissing,
    ) -> Result<Option<usize>, PlanStop> {
        let planned = drafts
            .iter()
            .position(|draft| draft.file.path == path && draft.file.status != FileStatus::Skipped);
        if planned.is_some() {
            return Ok(planned);
        }
        if !self.deps.view.exists(Path::new(path)) {
            return match on_missing {
                OnMissing::Skip => Ok(None),
                OnMissing::Error => Err(self.stop(path, "the file is not there".into())),
            };
        }
        let text = self
            .deps
            .view
            .text(Path::new(path))
            .map_err(|e| self.stop(path, e.to_string()))?;
        drafts.push(Draft::read(path.to_string(), text));
        Ok(Some(drafts.len() - 1))
    }

    /// Whether the edit is still to make: its `when` phrase resolves (when it has one) and no
    /// line matches its `unless`.
    fn wanted(
        &self,
        path: &str,
        text: &str,
        when: Option<&str>,
        unless: Option<&str>,
    ) -> Result<bool, PlanStop> {
        if let Some(phrase) = when {
            let anchor = self.anchor(path, phrase)?;
            if !matches!(self.resolve(path, text, &anchor)?, Resolution::At(_)) {
                return Ok(false);
            }
        }
        let Some(pattern) = unless else {
            return Ok(true);
        };
        let filled = fill(pattern, &self.values.pairs()).map_err(PlanStop::Template)?;
        let regex = Regex::new(&filled).map_err(|e| {
            self.stop(
                path,
                format!("unless: the regex `{filled}` does not compile ({e})"),
            )
        })?;
        Ok(!text.lines().any(|line| regex.is_match(line)))
    }

    /// The first of the `at` phrases that resolves for the `inserting` text; when none does, the
    /// plan stops on the first one's miss, or the edit is left out (`on_missing = "skip"`).
    fn place(
        &self,
        path: &str,
        text: &str,
        inserting: &str,
        at: &[String],
        on_missing: OnMissing,
    ) -> Result<Option<crate::domain::anchor::Place>, PlanStop> {
        let mut first_miss: Option<String> = None;
        for phrase in at {
            let anchor = self.anchor(path, phrase)?;
            let resolved = self
                .deps
                .anchors
                .resolve_inserting(Path::new(path), text, &anchor, inserting)
                .map_err(|e| self.stop(path, e.to_string()))?;
            match resolved {
                Resolution::At(place) => return Ok(Some(place)),
                miss => {
                    first_miss
                        .get_or_insert_with(|| resolution_text(&anchor, file_name(path), &miss));
                }
            }
        }
        match on_missing {
            OnMissing::Skip => Ok(None),
            OnMissing::Error => Err(self.stop(path, first_miss.unwrap_or_default())),
        }
    }

    fn anchor(&self, path: &str, phrase: &str) -> Result<Anchor, PlanStop> {
        let filled = fill(phrase, &self.values.pairs()).map_err(PlanStop::Template)?;
        Anchor::parse(&filled).map_err(|why| self.stop(path, why))
    }

    fn resolve(&self, path: &str, text: &str, anchor: &Anchor) -> Result<Resolution, PlanStop> {
        self.deps
            .anchors
            .resolve(Path::new(path), text, anchor)
            .map_err(|e| self.stop(path, e.to_string()))
    }

    /// A file that parsed before the edit and does not after it stops the plan; one that had
    /// errors already is not the edit's doing.
    fn refuse_a_new_parse_error(
        &self,
        loaded: &Arc<Loaded>,
        before: &str,
        after: &str,
        path: &str,
    ) -> Result<(), PlanStop> {
        let errors_of = |text: &str| {
            parse_errors_of(loaded, text).map_err(|e| PlanStop::Template(format!("{path}: {e}")))
        };
        if !errors_of(before)?.is_empty() {
            return Ok(());
        }
        match errors_of(after)?.first() {
            None => Ok(()),
            Some(line) => Err(PlanStop::DoesNotParse {
                template: format!("[[edits]] {} insert", self.number),
                file: path.into(),
                line: *line,
            }),
        }
    }

    fn stop(&self, path: &str, why: String) -> PlanStop {
        PlanStop::Anchor {
            edit: format!("[[edits]] {} insert", self.number),
            file: path.into(),
            why,
        }
    }
}

/// The last part of a path: the file's own name.
fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// One edit planned: its path kept, an existing file decided, its text rendered (or its file
/// copied unchanged) and parsed; a binary copy is never parsed. An owned create is planned by
/// [`draft_owned_file`].
fn draft_file(
    deps: &PlanDeps,
    generator: &Generator,
    values: &Values,
    edit: &Edit,
) -> Result<Draft, PlanStop> {
    let path = kept_path(deps.fences, edit.path(), values)?;
    if edit.is_owned() {
        return draft_owned_file(deps, generator, values, edit, path);
    }
    if deps.view.exists(Path::new(&path)) {
        return match edit {
            Edit::Create {
                on_exists: OnExists::Skip,
                ..
            } => Ok(skipped(path)),
            _ => Err(PlanStop::Exists { path }),
        };
    }
    let language = deps
        .grammars
        .for_path(Path::new(&path))
        .map_err(|e| PlanStop::Template(format!("{path}: {e}")))?;
    let draft = match edit.body() {
        EditBody::Copy(file) => Draft {
            file: PlannedFile::copied(path.clone(), generator.files[file].clone()),
            holes: Vec::new(),
        },
        EditBody::Text(text) => Draft {
            file: PlannedFile::new_file(path.clone(), text.clone()),
            holes: Vec::new(),
        },
        EditBody::Template(name) => {
            let template = &generator.templates[name];
            let rendered =
                render_in_language(generator, values, template, &path, language.as_deref())?;
            Draft {
                file: PlannedFile::new_file(path.clone(), rendered.text),
                holes: rendered.holes,
            }
        }
    };
    if let (Some(loaded), None) = (&language, &draft.file.binary) {
        refuse_a_parse_error(loaded, &draft.file.text, edit, &path)?;
    }
    Ok(draft)
}

/// An owned create planned: its whole text (see [`owned_text`]), new when the file is not
/// there, written again when it is spellbook's already (listed in `owned.toml`, its owned line
/// on top), and a stop naming `spellbook sync --own` when a file is there that spellbook does
/// not own.
///
/// Example: running `stow` for Workout again after its template changed plans
/// `stow/workouts/workout.rs` changed; with a hand-written file at that path and no entry, the
/// plan stops.
fn draft_owned_file(
    deps: &PlanDeps,
    generator: &Generator,
    values: &Values,
    edit: &Edit,
    path: String,
) -> Result<Draft, PlanStop> {
    let text = owned_text(deps, generator, values, edit, &path)?;
    let file = match deps.view.exists(Path::new(&path)) {
        false => PlannedFile::new_file(path, text),
        true => {
            let before = deps
                .view
                .text(Path::new(&path))
                .map_err(|e| PlanStop::Template(format!("{path}: {e}")))?;
            let owned = owned_files_in(deps.view)?;
            let comment = comment_marks_of(deps, &path)?;
            if !is_spellbooks(&owned, &path, &before, &comment) {
                return Err(PlanStop::OwnedNotRegistered {
                    path,
                    generator: generator.id.clone(),
                });
            }
            let text = with_line_ending(&text, &before);
            PlannedFile::changed(path, before, text)
        }
    };
    Ok(Draft {
        file: file.as_owned(owned_mark(generator, values)),
        holes: Vec::new(),
    })
}

/// The edit's path filled and kept only when it stays in the project and off the fences.
pub fn kept_path(fences: &Fences, create: &str, values: &Values) -> Result<String, PlanStop> {
    let filled = fill(create, &values.pairs()).map_err(PlanStop::Template)?;
    let path = relative_path(&filled).map_err(|why| PlanStop::PathRefused {
        path: filled.clone(),
        why,
    })?;
    if !fences.allows_relative(Path::new(&path)) || is_in_sorcerer_dir(Path::new(&path)) {
        return Err(PlanStop::PathRefused {
            path,
            why: fenced_text(),
        });
    }
    Ok(path)
}

fn fenced_text() -> String {
    "a fenced path (secrets such as .env files, .sorcerer/, .git/ and [model] not_evidence are \
     never written)"
        .into()
}

fn skipped(path: String) -> Draft {
    Draft {
        file: PlannedFile::left(path, FileStatus::Skipped),
        holes: Vec::new(),
    }
}

/// A template rendered with the placeholders of the language the path belongs to; a hole in a
/// file no language covers stops the plan.
pub fn render_in_language(
    generator: &Generator,
    values: &Values,
    template: &str,
    path: &str,
    language: Option<&Loaded>,
) -> Result<Rendered, PlanStop> {
    let Some(loaded) = language else {
        if let Some(hole) = first_placeholder_hole(template, generator) {
            return Err(PlanStop::NoLanguageForHole {
                path: path.into(),
                hole,
            });
        }
        return render(template, values, &generator.holes, &|_, _, _| {
            Err(String::new())
        })
        .map_err(|why| PlanStop::Template(format!("{path}: {why}")));
    };
    let placeholder_of = |kind: &str, name: &str, instruction: &str| {
        placeholder(&loaded.language, kind, name, instruction).map_err(|e| e.to_string())
    };
    render(template, values, &generator.holes, &placeholder_of)
        .map_err(|why| PlanStop::Template(format!("{path}: {why}")))
}

/// The first hole in a template that no `[holes.X]` fills (in any branch, taken or not), by its
/// name as written.
fn first_placeholder_hole(template: &str, generator: &Generator) -> Option<String> {
    let stood = holes_stood_in(template).ok()?;
    let nodes = parse_body(&stood.text).ok()?;
    holes_in(&nodes).into_iter().find_map(|hole| match hole {
        Node::Hole { name, .. } if !generator.holes.contains_key(stood.written_name(name)) => {
            Some(stood.written_name(name).to_string())
        }
        _ => None,
    })
}

fn refuse_a_parse_error(
    loaded: &Arc<Loaded>,
    text: &str,
    edit: &Edit,
    path: &str,
) -> Result<(), PlanStop> {
    let errors =
        parse_errors_of(loaded, text).map_err(|e| PlanStop::Template(format!("{path}: {e}")))?;
    match errors.first() {
        None => Ok(()),
        Some(line) => Err(PlanStop::DoesNotParse {
            template: match edit.body() {
                EditBody::Template(name) => format!("templates/{name}"),
                EditBody::Text(_) => "its text".into(),
                EditBody::Copy(file) => format!("files/{file}"),
            },
            file: path.into(),
            line: *line,
        }),
    }
}
