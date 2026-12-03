//! Owned files kept: each file `owned.toml` lists written again from its generator's template
//! and the inputs it was made with, as the project is now, and the whole file planned when it
//! no longer has the same tokens (`spellbook sync`), found (`check`), or taken over on purpose
//! (`spellbook sync --own`). Nothing is written here; `apply_plan` writes a sync like any plan.
//!
//! What sync may overwrite is narrow on purpose: only a file `owned.toml` lists, only while its
//! first line still says spellbook owns it, and never while its inputs do not bind (the root
//! half typed) or its root's record is stale (the model changed since the tables were
//! approved): those files are left as they are, and said.

use std::collections::BTreeMap;
use std::path::Path;

use sorcerer_core::domain::token_fingerprint::same_tokens;

use crate::domain::aggregate_record::{RecordAge, record_problem_text};
use crate::domain::change::with_line_ending;
use crate::domain::finding::{Finding, OWNED_BROKEN, OWNED_STALE, OWNED_WAITS, fingerprint};
use crate::domain::generator::{Edit, Generator, InputKind};
use crate::domain::inputs::{Given, Values, input_stop_text};
use crate::domain::owned_files::{OWNED_FILES, OwnedEntry, has_owned_header};
use crate::domain::plan::{
    FileStatus, OwnedMark, PlanStop, PlannedFile, plan_stop_text, sentence_lines,
};
use crate::domain::rule::Severity;
use crate::usecases::choices_for::{Resolved, resolve_inputs};
use crate::usecases::owned_writing::{
    comment_marks_of, owned_files_in, owned_files_planned, owned_mark, owned_text,
};
use crate::usecases::plan_generation::{PlanDeps, kept_path, refuse_what_it_does_not_write};
use crate::usecases::propose_tables::{TablesAsked, aggregate_of};

/// The owned files a sync writes again (or new, when one was deleted), the ones it leaves and
/// why, and how many files spellbook owns.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeptOwned {
    pub files: Vec<PlannedFile>,
    pub left: Vec<OwnedLeft>,
    pub owned: usize,
}

/// An owned file sync leaves as it is, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedLeft {
    pub path: String,
    pub why: LeftBecause,
}

/// Why sync leaves an owned file as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeftBecause {
    /// Its inputs do not bind now, or its generator, edit or template is gone or broken: the
    /// sentence saying which.
    DoesNotBind(String),
    /// Its root's record is stale: what changed in the model since the tables were approved,
    /// and the generator to run again.
    RecordStale {
        what_changed: String,
        generator: String,
    },
    /// Its first line no longer says spellbook owns it: the person took it back.
    TakenBack { generator: String },
}

impl OwnedLeft {
    /// The finding's rule: `owned-waits` for a stale record, `owned-broken` for the rest.
    pub fn rule(&self) -> &'static str {
        match self.why {
            LeftBecause::RecordStale { .. } => OWNED_WAITS,
            LeftBecause::DoesNotBind(_) | LeftBecause::TakenBack { .. } => OWNED_BROKEN,
        }
    }

    /// The sentence a person reads.
    ///
    /// Example: `src/x/workout_rows.rs waits: the model changed since its tables were approved
    /// (Workout.place is new); run persistence again`.
    pub fn text(&self) -> String {
        let path = &self.path;
        match &self.why {
            LeftBecause::DoesNotBind(why) => format!("{path} is not kept current: {why}"),
            LeftBecause::RecordStale {
                what_changed,
                generator,
            } => format!(
                "{path} waits: the model changed since its tables were approved \
                 ({what_changed}); run {generator} again"
            ),
            LeftBecause::TakenBack { generator } => format!(
                "{path} has no spellbook:owned line, so spellbook leaves it (to keep it, remove \
                 its entry from {OWNED_FILES}; to have spellbook own it again, run spellbook \
                 sync --own {generator})"
            ),
        }
    }
}

/// Keeps every owned file: (1) `owned.toml`, which must read; (2) each entry written now (see
/// [`state_of`]); (3) each file that differs planned whole, each left one said.
///
/// Example: after `rows.rs.dt` gains a line, a project whose `owned.toml` lists
/// `src/features/workouts/adapters/workout_rows.rs` plans that file changed (+1 −0).
pub fn plan_owned(deps: &PlanDeps) -> Result<KeptOwned, PlanStop> {
    kept_among(deps, |_| true)
}

/// The owned files whose path is wanted, kept (see [`plan_owned`]).
fn kept_among(deps: &PlanDeps, wanted: impl Fn(&str) -> bool) -> Result<KeptOwned, PlanStop> {
    let owned = owned_files_in(deps.view)?;
    let entries: Vec<&OwnedEntry> = owned
        .entries()
        .filter(|entry| wanted(&entry.path))
        .collect();
    let kept = entries.iter().fold(
        KeptOwned {
            owned: entries.len(),
            ..KeptOwned::default()
        },
        |kept, entry| kept.with(entry, state_of(deps, entry)),
    );
    Ok(kept)
}

/// What one owned file is now.
enum OwnedState {
    /// It has the tokens its template gives.
    Fresh,
    /// It differs, or is missing: the whole file planned.
    Stale(Box<PlannedFile>),
    /// Sync leaves it as it is.
    Left(LeftBecause),
}

impl KeptOwned {
    fn with(mut self, entry: &OwnedEntry, state: OwnedState) -> KeptOwned {
        match state {
            OwnedState::Fresh => {}
            OwnedState::Stale(file) => self.files.push(*file),
            OwnedState::Left(why) => self.left.push(OwnedLeft {
                path: entry.path.clone(),
                why,
            }),
        }
        self
    }
}

/// One owned file as its template gives it now: (1) its generator loaded; (2) its inputs bound
/// against the project now, a tables input from the record's approved tables (see
/// [`bound_inputs`]); (3) the owned create whose path fills to the entry's path; (4) the text
/// rendered with the owned line on top; (5) the file compared by tokens, so a formatter's
/// reflow is no difference. A file whose owned line is gone is left as it is.
fn state_of(deps: &PlanDeps, entry: &OwnedEntry) -> OwnedState {
    let written = match WrittenNow::bind(deps, &entry.generator, &entry.inputs) {
        Ok(written) => written,
        Err(why) => return OwnedState::Left(why),
    };
    let text = match written.text_at(deps, &entry.path) {
        Ok(text) => text,
        Err(why) => return OwnedState::Left(why),
    };
    let mark = owned_mark(&written.generator, &written.values);
    compared(deps, entry, text, mark)
}

/// The rendered text against the file: missing is new, a file without its owned line is left,
/// the same tokens are fresh, anything else is changed whole.
fn compared(deps: &PlanDeps, entry: &OwnedEntry, text: String, owned: OwnedMark) -> OwnedState {
    let path = Path::new(&entry.path);
    let mark = |file: PlannedFile| Box::new(file.as_owned(owned));
    if !deps.view.exists(path) {
        return OwnedState::Stale(mark(PlannedFile::new_file(entry.path.clone(), text)));
    }
    let before = match deps.view.text(path) {
        Ok(before) => before,
        Err(e) => return OwnedState::Left(LeftBecause::DoesNotBind(e.to_string())),
    };
    let comment = match comment_marks_of(deps, &entry.path) {
        Ok(comment) => comment,
        Err(stop) => return OwnedState::Left(LeftBecause::DoesNotBind(plan_stop_text(&stop))),
    };
    if !has_owned_header(&before, &comment) {
        return OwnedState::Left(LeftBecause::TakenBack {
            generator: entry.generator.clone(),
        });
    }
    let language = deps.grammars.for_path(path).ok().flatten();
    match same_tokens(language.as_deref(), &before, &text) {
        Ok(true) => OwnedState::Fresh,
        _ => {
            let text = with_line_ending(&text, &before);
            OwnedState::Stale(mark(PlannedFile::changed(entry.path.clone(), before, text)))
        }
    }
}

/// A generator with its inputs bound against the project now: what its owned files are written
/// from.
struct WrittenNow {
    generator: Generator,
    values: Values,
}

impl WrittenNow {
    /// The generator loaded and these inputs bound (see [`bound_inputs`]) and resolved, and no
    /// `[[refuse]]` of it holding for them; why not, when it cannot be.
    fn bind(
        deps: &PlanDeps,
        generator: &str,
        inputs: &BTreeMap<String, String>,
    ) -> Result<WrittenNow, LeftBecause> {
        let generator = match deps.generators.named(generator) {
            Some(Ok(generator)) => generator,
            Some(Err(problem)) => return Err(LeftBecause::DoesNotBind(problem.to_string())),
            None => return Err(LeftBecause::DoesNotBind(no_generator_text(generator))),
        };
        let given = bound_inputs(deps, &generator, inputs)?.with_project_folder(deps.project_root);
        let values = match resolve_inputs(&deps.input_sources(), &generator, &given) {
            Resolved::Ready(values) => values,
            Resolved::Stop(stop) => return Err(LeftBecause::DoesNotBind(input_stop_text(&stop))),
        };
        refuse_what_it_does_not_write(&generator, &values)
            .map_err(|stop| LeftBecause::DoesNotBind(refused_in_sync_text(&stop)))?;
        Ok(WrittenNow { generator, values })
    }

    /// The text of the owned file at this path: the owned create whose path fills to it,
    /// rendered.
    fn text_at(&self, deps: &PlanDeps, path: &str) -> Result<String, LeftBecause> {
        let edit = self
            .owned_edits(deps)
            .into_iter()
            .find(|(written, _)| written == path)
            .map(|(_, edit)| edit)
            .ok_or_else(|| LeftBecause::DoesNotBind(no_edit_text(&self.generator.id, path)))?;
        owned_text(deps, &self.generator, &self.values, edit, path)
            .map_err(|stop| LeftBecause::DoesNotBind(plan_stop_text(&stop)))
    }

    /// The generator's owned creates whose `when_input` holds, each with the path it fills to.
    fn owned_edits(&self, deps: &PlanDeps) -> Vec<(String, &Edit)> {
        let pairs = self.values.pairs();
        self.generator
            .edits
            .iter()
            .filter(|edit| edit.is_owned() && edit.when_input().holds(&pairs))
            .filter_map(|edit| {
                kept_path(deps.fences, edit.path(), &self.values)
                    .ok()
                    .map(|path| (path, edit))
            })
            .collect()
    }
}

/// The inputs an owned file is written with: those it was made with, but each tables input
/// bound to the tables its root's record approved (binding answer 1: the file follows the
/// approved tables, so it changes with the repository and the migration, when the step that
/// approves tables runs again). While the record is stale the file waits; with no record, the
/// changes it was made with stand.
///
/// Example: made with `tables = ""`, and the record since approved
/// `Workout.entries=logged_entries`: the file is written with `tables =
/// Workout.entries=logged_entries`.
fn bound_inputs(
    deps: &PlanDeps,
    generator: &Generator,
    inputs: &BTreeMap<String, String>,
) -> Result<Given, LeftBecause> {
    let sources = deps.input_sources();
    generator
        .inputs
        .iter()
        .try_fold(Given(inputs.clone()), |given, (name, input)| {
            let InputKind::Tables { of } = &input.kind else {
                return Ok(given);
            };
            let root = given.get(of).unwrap_or_default().to_string();
            let asked = TablesAsked {
                input: name,
                changes: "",
                root_input: of,
                root: &root,
            };
            let aggregate = aggregate_of(&sources, generator, &asked)
                .map_err(|stop| LeftBecause::DoesNotBind(input_stop_text(&stop)))?;
            let approved = match sources.records.read(&aggregate.feature, &aggregate.name) {
                Ok(None) => return Ok(given),
                Ok(Some(record)) => match record.age(aggregate) {
                    RecordAge::Current => record.changes().written(),
                    RecordAge::Stale { what_changed } => {
                        return Err(LeftBecause::RecordStale {
                            what_changed,
                            generator: generator.id.clone(),
                        });
                    }
                },
                Err(problem) => {
                    return Err(LeftBecause::DoesNotBind(record_problem_text(&problem)));
                }
            };
            let mut bound = given.0;
            bound.insert(name.clone(), approved);
            Ok(Given(bound))
        })
}

fn no_generator_text(generator: &str) -> String {
    format!("the project has no generator {generator}")
}

/// Why a generator's `[[refuse]]` keeps sync from writing a file: the generator, then each
/// sentence on its own line. Nothing is written by a sync that leaves a file, so unlike a plan's
/// stop it does not say so.
///
/// Example: `Keep does not write this shape of the root:` and below it `- Workout.sets.load is
/// two deep: …`.
fn refused_in_sync_text(stop: &PlanStop) -> String {
    match stop {
        PlanStop::Refused {
            generator,
            sentences,
        } => format!(
            "{generator} does not write this shape of the root:{}",
            sentence_lines(sentences)
        ),
        other => plan_stop_text(other),
    }
}

/// "keep has no owned create that writes src/x.rs now".
fn no_edit_text(generator: &str, path: &str) -> String {
    format!("{generator} has no owned create that writes {path} now")
}

/// Takes a generator's owned files over (`spellbook sync --own`): (1) the generator, which must
/// have an owned create; (2) the given inputs bound as a sync binds them (the record's approved
/// tables); (3) each owned create's file written whole, replacing whatever is there (the person
/// asked); (4) their entries in `owned.toml`. A record that is stale, or inputs that do not
/// bind, stop it with the sentence a sync would say.
///
/// Example: `sync --own keep --set root=Workout --set tables=` over a hand-written
/// `workout_rows.rs` plans it changed, owned line on top, and `owned.toml` with its entry.
pub fn plan_take_over(
    deps: &PlanDeps,
    generator: &str,
    given: &Given,
) -> Result<Vec<PlannedFile>, PlanStop> {
    let written = WrittenNow::bind(deps, generator, &given.0).map_err(|why| {
        PlanStop::Template(
            OwnedLeft {
                path: format!("{generator}'s owned files"),
                why,
            }
            .text(),
        )
    })?;
    let edits = written.owned_edits(deps);
    if edits.is_empty() {
        return Err(PlanStop::Generator(no_owned_create_text(generator)));
    }
    let files = edits
        .iter()
        .map(|(path, edit)| taken_over(deps, &written, path, edit))
        .collect::<Result<Vec<_>, _>>()?;
    let paths: Vec<String> = edits.into_iter().map(|(path, _)| path).collect();
    let list = owned_files_planned(deps.view, &written.generator, &written.values, &paths)?;
    Ok(files.into_iter().chain(list).collect())
}

/// One owned file taken over: its whole text, new or in place of the file there.
fn taken_over(
    deps: &PlanDeps,
    written: &WrittenNow,
    path: &str,
    edit: &Edit,
) -> Result<PlannedFile, PlanStop> {
    let text = owned_text(deps, &written.generator, &written.values, edit, path)?;
    let file = match deps.view.exists(Path::new(path)) {
        false => PlannedFile::new_file(path.into(), text),
        true => {
            let before = deps
                .view
                .text(Path::new(path))
                .map_err(|e| PlanStop::Template(format!("{path}: {e}")))?;
            let text = with_line_ending(&text, &before);
            PlannedFile::changed(path.into(), before, text)
        }
    };
    Ok(file.as_owned(owned_mark(&written.generator, &written.values)))
}

fn no_owned_create_text(generator: &str) -> String {
    format!("{generator} has no owned create (an [[edits]] create with owned = true) to take over")
}

/// The findings of the owned files among the given files (every one when `None`), each on
/// line 1: `owned-stale`, an error (sync would write it again, with how many lines);
/// `owned-waits`, a warning (its record is stale: a field added to the root does not fail the
/// check until the tables are approved again); and `owned-broken`, a warning (its inputs do not
/// bind, or its owned line is gone).
///
/// Example: after `rows.rs.dt` changed, `src/x/workout_rows.rs:1` has `owned-stale`,
/// "src/x/workout_rows.rs is out of date (+1 −1): spellbook owns it, and sync writes it again".
pub fn owned_findings(deps: &PlanDeps, files: Option<&[String]>) -> Result<Vec<Finding>, PlanStop> {
    let kept = kept_among(deps, |path| {
        files.is_none_or(|files| files.iter().any(|file| file == path))
    })?;
    let stale = kept
        .files
        .iter()
        .map(|file| owned_finding(OWNED_STALE, &file.path, Severity::Error, stale_text(file)));
    let left = kept
        .left
        .iter()
        .map(|left| owned_finding(left.rule(), &left.path, Severity::Warn, left.text()));
    Ok(stale.chain(left).collect())
}

fn owned_finding(rule: &str, path: &str, severity: Severity, message: String) -> Finding {
    Finding {
        rule: rule.into(),
        file: path.into(),
        line: 1,
        severity,
        message,
        fingerprint: fingerprint(rule, path),
        node_text: String::new(),
        region: None,
        existing: false,
    }
}

/// `src/x/workout_rows.rs is out of date (+1 −1): spellbook owns it, and sync writes it again`;
/// for a deleted file, `… is missing: …`.
pub fn stale_text(file: &PlannedFile) -> String {
    let what = match file.status {
        FileStatus::New => "is missing".to_string(),
        _ => format!("is out of date (+{} \u{2212}{})", file.added, file.removed),
    };
    format!(
        "{} {what}: spellbook owns it, and sync writes it again",
        file.path
    )
}
