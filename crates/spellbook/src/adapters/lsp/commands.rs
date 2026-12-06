//! The sixteen commands the editor's pickers, its generator window, its "what I read" screen,
//! its step actions and its test keys run, and the capabilities that announce them.
//!
//! - `spellbook.generators []`
//! - `spellbook.choices [generator, inputs, input]`
//! - `spellbook.form [generator, inputs, here?]`: the generator's form (`describe_form.rs`):
//!   each input's control, label, help, choices, value now and problem; `here` is the editor's
//!   current file relative to the root (or null), whose feature an enum preselects. The reply
//!   also carries `given` (what the person edited, built from `inputs`) and `plan_inputs` (what
//!   to send to `spellbook.plan` as the form stands), as `spellbook.formEdit`'s does
//! - `spellbook.formEdit [generator, given, here, edit]`: the form after one edit
//!   (`edit_form.rs`), `{ given, inputs, plan_inputs }`. `given` is what the last reply carried,
//!   `{ "version": 1, "values": { … } }`, which the editor keeps and never reads; a `given` of
//!   another version is a `stop` saying to open the form again. `edit` is `{ input, text }` (a
//!   text box or a menu set, `""` emptying it), a row's part or flag (`{ input, row, part, text
//!   }`, `{ input, row, flag, on }`), `{ input, add_row: true }`, `{ input, remove_row }`, a tick
//!   (`{ input, pick, on }`), or a tables edit (`rename`, `put_back`, `judge`); see
//!   `domain/form_edit.rs`. An edit that cannot be made (a row past the end, a made box) is a
//!   `stop` with its sentence. The server keeps nothing between requests
//! - `spellbook.plan [generator, inputs, fix?]`: with `fix` (`{ file, line, rule, index,
//!   version }`), the fix of that finding; a changed file comes with its `hunks`, `added` and
//!   `removed` (and `region` when a region's block is what changes), and the plan with the
//!   `fix` it is. The generator `sync` is the owned regions' refresh (`sync_on_save.rs`)
//! - `spellbook.apply [plan id, options?]`: with `{ "open_first_hole": false }` the first hole
//!   is not opened (the status buffer keeps the focus); replies with `changed`, `saved_to_disk` (the changed files the
//!   server wrote to disk; the rest of `changed` the editor landed, its buffers to save),
//!   `written`, `skipped`, `refused`, `holes`, `first` (the first hole's file and line) and
//!   `stops`, the holes this plan wrote in the order to walk them (each with the `generation`
//!   that left it); the changed files open in the editor are landed by it first (`landing.rs`)
//! - `spellbook.model [name or path, show?]`: what was read in an aggregate, from the files as
//!   the editor has them: `{ aggregate, lines, problems }` (the model as JSON, the screen, the
//!   problems), `{ not_aggregate, path }` for a file that is not one, or `{ stop }`. With
//!   `show`, the server also shows the screen as a message, so an editor with no code of its
//!   own for it (VS Code) shows it from the code action alone
//! - `spellbook.steps [sequence, root]`: where the root stands in the sequence, the checklist
//!   (`steps.rs`); `spellbook.check [sequence, root, step]` runs that step's check (from 1) on a
//!   thread, only in a trusted project, and answers the same with `output_tail` or `problem`
//! - `spellbook.status [root, file]`: the status of a root (`root_status.rs`), each argument a
//!   string or null: the root by name, or the one `file` (absolute, or from the project's root)
//!   belongs to, else the one worked on last. Its steps in every sequence with their holes and
//!   what Enter does, and every root's progress (`steps.rs`)
//! - `spellbook.next [root, what?]`: what to do next on a root (the lenses and the first code
//!   action run it). The editors take it first and do the status's `next.do` themselves; the
//!   server answers for one that does not: a form is the command line to run (`{ message }`,
//!   shown), a file or a hole is opened (`{}`), a check is run as `spellbook.check` runs it, a
//!   sentence is said (`{ message }`), and the status (also when `what` is `"status"`) is shown
//!   as text and answered `{ status }`. A root that does not read is a `stop`
//! - `spellbook.open [generator, inputs, show?]`: the step a code action offers over a root.
//!   sorcerer.nvim runs it itself (its window on the generator, the inputs given); the server
//!   answers `{ message }`, the command line to run, and with `show` shows it, for VS Code
//! - `spellbook.test [{ uri, position?, scope }]`, `spellbook.testStop []`,
//!   `spellbook.testResults []`, `spellbook.testsFor [{ uri, position?, editorPicks? }]`: tests in
//!   the editor (`test_runs.rs`)
//!
//! A reply is JSON the plugin reads; a refusal the person must hear is `{ "stop": "<sentence>" }`
//! in the reply. An error answers only a malformed or unknown command.

use std::collections::BTreeMap;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lsp_server::{ErrorCode, ResponseError};
use lsp_types::{
    CodeActionProviderCapability, CodeLensOptions, ExecuteCommandOptions, ExecuteCommandParams,
    MessageType, ServerCapabilities,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sorcerer_core::domain::project::Project;
use sorcerer_lsp::Reply;

use super::diagnostics::file_diagnostics_over;
use super::landing::{CANNOT_EDIT, changed_since_text};
use super::plans::KeptPlan;
use super::{NOT_TRUSTED, Server, lock};
use crate::adapters::generator_dir::{project_model_conventions, project_tables};
use crate::adapters::toml_records::TomlRecords;
use crate::adapters::wiring::{Wired, wired};
use crate::domain::aggregate::Aggregate;
use crate::domain::aggregate_text::{
    no_model_toml_text, not_an_aggregate_text, problem_lines, read_back_text,
    read_back_with_problems,
};
use crate::domain::config::{SPELLBOOK_IS_OFF, spellbook_config};
use crate::domain::form_edit::FormEdit;
use crate::domain::form_given::{FormGiven, FormGivenStop, another_version_text};
use crate::domain::generator::Generator;
use crate::domain::inputs::{Given, InputStop, input_stop_text};
use crate::domain::plan::{Plan, PlanStop, plan_stop_text};
use crate::ports::generators::Generators;
use crate::ports::workspace::{WriteRefused, write_refused_text};
use crate::usecases::apply_plan::{AppliedGeneration, ChangesLanded, apply_plan};
use crate::usecases::choices_for::{InputSources, choices_for};
use crate::usecases::edit_form::{EditRefused, EditedForm, FormPlace, edit_form, form_reply};
use crate::usecases::find_aggregates::{FoundAggregates, find_aggregates};
use crate::usecases::list_generators::list_generators;
use crate::usecases::plan_fix::{FindingAt, plan_fix};
use crate::usecases::plan_generation::{PlanDeps, plan_generation};
use crate::usecases::planned_view::PlannedView;
use crate::usecases::sequence_places::{
    as_refs, begun_after_apply, loaded_sequences, with_start_note,
};
use crate::usecases::sync_regions::{NO_REGIONS, SYNC_GENERATOR, SyncMode};

pub(super) const GENERATORS: &str = "spellbook.generators";
pub(super) const CHOICES: &str = "spellbook.choices";
pub(super) const PLAN: &str = "spellbook.plan";
pub(super) const APPLY: &str = "spellbook.apply";
pub(super) const FORM: &str = "spellbook.form";
/// The form after one edit, from what the person edited before it (`edit_form.rs`).
pub(super) const FORM_EDIT: &str = "spellbook.formEdit";
pub(super) const MODEL: &str = "spellbook.model";
/// Opens a generator's form with some inputs given. An editor with a window of its own
/// (sorcerer.nvim) runs it itself; the server's answer is the command line to run, for an editor
/// with none.
pub(super) const OPEN: &str = "spellbook.open";
/// Where a root stands in a sequence (`steps.rs`).
pub(super) const STEPS: &str = "spellbook.steps";
/// Runs one step's check, then answers as `spellbook.steps` (`steps.rs`).
pub(super) const CHECK: &str = "spellbook.check";
/// The status of a root: its steps in every sequence, and every root's progress (`steps.rs`).
pub(super) const STATUS: &str = "spellbook.status";
/// What to do next on a root (`steps.rs`). The editors do it themselves; the server's answer is
/// for an editor that does not.
pub(super) const NEXT: &str = "spellbook.next";

/// Runs the tests for a place, a file, every test, the last run or its failures
/// (`test_runs.rs`).
pub(super) const TEST: &str = "spellbook.test";
/// Stops the test run going.
pub(super) const TEST_STOP: &str = "spellbook.testStop";
/// The last test run, drawn again.
pub(super) const TEST_RESULTS: &str = "spellbook.testResults";
/// Where the tests (or, from a test, the code) are.
pub(super) const TESTS_FOR: &str = "spellbook.testsFor";

/// Every command the server runs, as the capabilities announce them.
const COMMANDS: [&str; 16] = [
    GENERATORS,
    CHOICES,
    FORM,
    FORM_EDIT,
    PLAN,
    APPLY,
    MODEL,
    OPEN,
    STEPS,
    CHECK,
    STATUS,
    NEXT,
    TEST,
    TEST_STOP,
    TEST_RESULTS,
    TESTS_FOR,
];

/// What a sync asked to set a region up without naming it is told.
const INIT_NAMES_NO_REGION: &str =
    "a sync with mode init names the region to set up (region = NAME)";

/// What an apply of an unknown, expired or already applied plan is told.
const PLAN_GONE: &str = "that plan is gone (plans last ten minutes); make it again";

/// The sixteen commands, and code actions (a finding's fixes, and what was read in an aggregate).
pub(super) fn capabilities() -> ServerCapabilities {
    ServerCapabilities {
        code_action_provider: Some(CodeActionProviderCapability::Simple(true)),
        code_lens_provider: Some(CodeLensOptions {
            resolve_provider: Some(false),
        }),
        execute_command_provider: Some(ExecuteCommandOptions {
            commands: COMMANDS.map(String::from).to_vec(),
            ..ExecuteCommandOptions::default()
        }),
        ..ServerCapabilities::default()
    }
}

impl Server {
    /// Runs one of the commands and answers through `reply`: at once, or (an apply whose
    /// changes the editor lands) once the editor has answered the edit. A refusal the person
    /// must hear (an untrusted project, a plan that stopped) is a `stop` in the reply; an error
    /// answers only a malformed command.
    pub(super) fn execute(self: &Arc<Self>, params: Value, reply: Reply) {
        let params: ExecuteCommandParams = match serde_json::from_value(params) {
            Ok(params) => params,
            Err(e) => return reply.send(Err(invalid(e))),
        };
        let command = params.command.as_str();
        if !COMMANDS.contains(&command) {
            return reply.send(Err(invalid(format!("no command {command}"))));
        }
        let wired = match self.wired_for_commands() {
            Ok(wired) => wired,
            Err(sentence) => return reply.send(Ok(stop(&sentence))),
        };
        let arguments = &params.arguments;
        match command {
            GENERATORS => reply.send(Ok(self.generators(&wired))),
            CHOICES => reply.send(self.choices(&wired, arguments)),
            FORM => reply.send(self.form(&wired, arguments)),
            FORM_EDIT => reply.send(self.form_edit(&wired, arguments)),
            PLAN => reply.send(self.plan(&wired, arguments)),
            MODEL => reply.send(self.model(&wired, arguments)),
            OPEN => reply.send(self.open_step(arguments)),
            STEPS => reply.send(self.steps(&wired, arguments)),
            CHECK => self.check(&wired, arguments, reply),
            STATUS => reply.send(self.status(&wired, arguments)),
            NEXT => self.next(&wired, arguments, reply),
            TEST => self.test(&wired, arguments, reply),
            TEST_STOP => reply.send(Ok(self.test_stop())),
            TEST_RESULTS => reply.send(Ok(self.test_results(&wired))),
            TESTS_FOR => reply.send(self.tests_for(&wired, arguments)),
            _ => self.apply(&wired, arguments, reply),
        }
    }

    /// The project's adapters, or the sentence that says why spellbook cannot run in it.
    pub(super) fn wired_for_commands(&self) -> Result<Wired, String> {
        let project: Project =
            (self.cfg.open)(&self.root).map_err(|e| format!("spellbook: {e:#}"))?;
        self.wired_from(project)
    }

    /// The adapters of a project already opened, or the sentence that says why spellbook
    /// cannot run in it (not trusted, turned off).
    pub(super) fn wired_from(&self, project: Project) -> Result<Wired, String> {
        if !self.trusted(&project) {
            return Err(NOT_TRUSTED.to_string());
        }
        if !spellbook_config(&project)
            .map_err(|e| format!("spellbook: {e:#}"))?
            .enabled
        {
            return Err(SPELLBOOK_IS_OFF.to_string());
        }
        wired(project, self.cfg.cache.clone(), self.cfg.clock.clone())
            .map_err(|e| format!("spellbook: {e:#}"))
    }

    /// The generators for the picker; a broken one is left out and logged. Sequences are not
    /// listed: the status shows them.
    fn generators(&self, wired: &Wired) -> Value {
        let mut summaries = Vec::new();
        let loaded_sequences = loaded_sequences(&wired.sequences);
        let sequences = as_refs(&loaded_sequences);
        for loaded in list_generators(&wired.generators, &sequences, &wired.project.root) {
            match loaded {
                Ok(summary) => summaries.push(json!(summary)),
                Err(problem) => self
                    .client
                    .log(&format!("spellbook: a generator was left out: {problem}")),
            }
        }
        json!(summaries)
    }

    /// `[generator, inputs so far, input]`: the values the input may take now.
    fn choices(&self, wired: &Wired, arguments: &[Value]) -> Result<Value, ResponseError> {
        let name = text_argument(arguments, 0)?;
        let given = given_argument(arguments, 1).with_project_folder(&wired.project.root);
        let input = text_argument(arguments, 2)?;
        let generator = match generator_named(wired, &name) {
            Ok(generator) => generator,
            Err(sentence) => return Ok(stop(&sentence)),
        };
        let view = self.view_as_edited(wired);
        let records = self.records_as_edited(wired);
        let sources = InputSources::new(&view, &wired.shapes, &records);
        Ok(match choices_for(&sources, &generator, &given, &input) {
            Ok(choices) => json!({ "choices": choices }),
            Err(why) => stop(&input_stop_text(&why)),
        })
    }

    /// `[generator, inputs so far, here?]`: the generator's form, read over the files as the
    /// editor has them, as the plan is. The inputs are those the person gave or edited; an
    /// input left out gets the value the plan would take, so a default follows the inputs it
    /// reads until the person edits it.
    fn form(&self, wired: &Wired, arguments: &[Value]) -> Result<Value, ResponseError> {
        let name = text_argument(arguments, 0)?;
        let given = given_argument(arguments, 1);
        let here = here_argument(arguments, 2);
        self.drawn_form(
            wired,
            &name,
            here.as_deref(),
            |sources, generator, place| {
                let given = FormGiven::from_given(&given, generator);
                Ok(form_reply(sources, generator, given, place))
            },
        )
    }

    /// `[generator, given, here, edit]`: the form after one edit, from the `given` the last
    /// reply carried. A `given` of another version is a stop, and so is an edit that cannot be
    /// made (a row past the end, a made tick box); one that is not a `given`, an edit of a shape
    /// this server does not know, or one that does not fit its input, is a malformed command.
    fn form_edit(&self, wired: &Wired, arguments: &[Value]) -> Result<Value, ResponseError> {
        let name = text_argument(arguments, 0)?;
        let given = match FormGiven::read(arguments.get(1).unwrap_or(&Value::Null)) {
            Ok(given) => given,
            Err(FormGivenStop::AnotherVersion) => return Ok(stop(&another_version_text())),
            Err(FormGivenStop::Malformed(why)) => return Err(invalid(why)),
        };
        let here = here_argument(arguments, 2);
        let edit = FormEdit::read(arguments.get(3).unwrap_or(&Value::Null)).map_err(invalid)?;
        self.drawn_form(
            wired,
            &name,
            here.as_deref(),
            |sources, generator, place| {
                let given = given.declared_by(generator);
                edit_form(sources, generator, given, place, &edit)
            },
        )
    }

    /// The form `draw` makes for the generator, over the files and records as the editor has
    /// them; a generator that does not load is a stop, and so is an edit `draw` refuses with a
    /// sentence; one it refuses as malformed is an error.
    fn drawn_form(
        &self,
        wired: &Wired,
        name: &str,
        here: Option<&Path>,
        draw: impl FnOnce(&InputSources, &Generator, &FormPlace) -> Result<EditedForm, EditRefused>,
    ) -> Result<Value, ResponseError> {
        let generator = match generator_named(wired, name) {
            Ok(generator) => generator,
            Err(sentence) => return Ok(stop(&sentence)),
        };
        let view = self.view_as_edited(wired);
        let records = self.records_as_edited(wired);
        let sources = InputSources::new(&view, &wired.shapes, &records);
        let place = FormPlace {
            project_root: &wired.project.root,
            here,
        };
        match draw(&sources, &generator, &place) {
            Ok(form) => Ok(edited_form_reply(form)),
            Err(EditRefused::Stop(sentence)) => Ok(stop(&sentence)),
            Err(EditRefused::Malformed(why)) => Err(invalid(why)),
        }
    }

    /// The project as the editor has it: an open file's unsaved text over the disk. What the
    /// form, the choices, the plan and `spellbook.model` all read, so they agree.
    pub(super) fn view_as_edited<'w>(&self, wired: &'w Wired) -> PlannedView<'w> {
        PlannedView::new(&wired.view, self.editor_documents(wired).texts)
    }

    /// The aggregates' records as the editor has them: an open record's unsaved text over the
    /// disk. A tables input reads them so the form, the plan and `spellbook tables` agree.
    pub(super) fn records_as_edited<'w>(&self, wired: &'w Wired) -> TomlRecords<'w> {
        TomlRecords {
            view: Box::new(self.view_as_edited(wired)),
            root: wired.project.root.clone(),
        }
    }

    /// `[generator, inputs, fix?]`: the plan, kept for its apply; nothing is written. With a
    /// `fix`, the plan is the fix of the finding it names (planned by the fix's own generator)
    /// and keeps the document's version for the apply.
    fn plan(&self, wired: &Wired, arguments: &[Value]) -> Result<Value, ResponseError> {
        let name = text_argument(arguments, 0)?;
        let given = given_argument(arguments, 1);
        let fix = fix_argument(arguments, 2)?;
        let planned = match &fix {
            _ if name == SYNC_GENERATOR => self.planned_sync(wired, &given),
            Some(fix) => planned_fix(wired, fix, &given).map(|plan| {
                let versions = fix.version.map(|version| (fix.file.clone(), version));
                KeptPlan {
                    plan,
                    versions: versions.into_iter().collect(),
                }
            }),
            None => self.planned_generation(wired, &name, &given),
        };
        Ok(match planned {
            Ok(kept) => {
                let reply = json!(kept.plan);
                lock(&self.plans).keep(kept, self.cfg.clock.now());
                reply
            }
            Err(stop_reply) => stop_reply,
        })
    }

    /// The sync the editor asks for by the generator name `sync`: the refresh of every region,
    /// or with `mode` `init` the region named by `region` set up as well. A region's quick fix
    /// sends its finding too; the sync needs only the inputs.
    ///
    /// Example: `["sync", { "region": "ports", "mode": "init", "file": "src/booking/ports/mod.rs" }]`
    /// plans `sync --init ports`. A project that declares no regions is told so (the command
    /// line's sentence), not that its regions are up to date.
    fn planned_sync(&self, wired: &Wired, given: &Given) -> Result<KeptPlan, Value> {
        let mode = match (
            given.0.get("mode").map(String::as_str),
            given.0.get("region"),
        ) {
            (Some("init"), Some(region)) => SyncMode::Init(region.clone()),
            (Some("init"), None) => return Err(stop(INIT_NAMES_NO_REGION)),
            _ => SyncMode::Refresh,
        };
        let sync = self
            .sync_planned(wired, &mode)
            .map_err(|why| plan_stop_reply(&why))?;
        if sync.keeps_nothing {
            return Err(stop(NO_REGIONS));
        }
        Ok(KeptPlan {
            plan: sync.plan,
            versions: sync.versions,
        })
    }

    /// A generator's plan, made over the files as the editor has them (an open file's unsaved
    /// text), with the version of each open file it changes; or the stop to reply with.
    fn planned_generation(
        &self,
        wired: &Wired,
        name: &str,
        given: &Given,
    ) -> Result<KeptPlan, Value> {
        let generator = generator_named(wired, name).map_err(|sentence| stop(&sentence))?;
        let documents = self.editor_documents(wired);
        let view = PlannedView::new(&wired.view, documents.texts.clone());
        let records = self.records_as_edited(wired);
        let deps = PlanDeps {
            view: &view,
            records: &records,
            ..wired.plan_deps()
        };
        let plan =
            plan_generation(&deps, &generator, given).map_err(|why| plan_stop_reply(&why))?;
        let loaded = loaded_sequences(&wired.sequences);
        let plan = with_start_note(plan, &as_refs(&loaded));
        Ok(KeptPlan {
            versions: documents.versions_of(&plan),
            plan,
        })
    }

    /// `[name or path, show?]`: what was read in the aggregate of that name (`Workout`,
    /// `workouts::Workout`) or in that file, from the files as the editor has them. With `show`,
    /// the answer is also shown as a message.
    fn model(&self, wired: &Wired, arguments: &[Value]) -> Result<Value, ResponseError> {
        let asked = text_argument(arguments, 0)?;
        let show = arguments.get(1).and_then(Value::as_bool).unwrap_or(false);
        let found = self.aggregates_as_edited(wired);
        let answer = match &found {
            Ok(found) => model_answer(found, &asked),
            Err(sentence) => ModelAnswer::Stop(sentence.clone()),
        };
        if show {
            self.client.say(MessageType::INFO, &answer.message());
        }
        Ok(answer.reply())
    }

    /// `[generator, inputs, show?]`: what an editor with no window of its own runs to take the
    /// step, `{ message }`; with `show`, the message is also shown.
    ///
    /// Example: `["persistence", { "root": "Workout" }, true]` shows `run spellbook new
    /// persistence --set root=Workout`.
    pub(super) fn open_step(&self, arguments: &[Value]) -> Result<Value, ResponseError> {
        let generator = text_argument(arguments, 0)?;
        let given = given_argument(arguments, 1);
        let message = open_step_text(&generator, &given);
        if arguments.get(2).and_then(Value::as_bool).unwrap_or(false) {
            self.client.say(MessageType::INFO, &message);
        }
        Ok(json!({ "message": message }))
    }

    /// Every aggregate of the project, read from the files as the editor has them; or the
    /// sentence that says why the model cannot be read (no `model.toml`, a broken one).
    pub(super) fn aggregates_as_edited(&self, wired: &Wired) -> Result<FoundAggregates, String> {
        let root = &wired.project.root;
        let conventions = project_model_conventions(root)?.ok_or_else(no_model_toml_text)?;
        let tables = project_tables(root)?;
        let view = self.view_as_edited(wired);
        find_aggregates(&view, &wired.shapes, &conventions, &tables)
            .map_err(|e| format!("spellbook: {e:#}"))
    }

    /// `[plan id]`: lands the plan's changed files, writes its new files, marks each hole and
    /// opens the first one. A plan is applied once. When the editor can apply edits, a fix's
    /// changed files land as one undoable edit, and a generation's or a sync's only those the
    /// editor has open (the others are written to disk); the rest waits for its answer. An
    /// editor that cannot apply edits has them written to disk, and the person is told so once.
    ///
    /// A second argument `{ "open_first_hole": false }` leaves the first hole's file closed: the
    /// status buffer applies so, and keeps the focus.
    fn apply(self: &Arc<Self>, wired: &Wired, arguments: &[Value], reply: Reply) {
        let id = match text_argument(arguments, 0) {
            Ok(id) => id,
            Err(e) => return reply.send(Err(e)),
        };
        let opens = FirstHole::asked(arguments.get(1));
        let taken = lock(&self.plans).take(&id, self.cfg.clock.now());
        let Some(kept) = taken else {
            return reply.send(Ok(stop(PLAN_GONE)));
        };
        if kept.plan.changed_files().is_empty() {
            return reply.send(Ok(self.applied(
                wired,
                kept.plan,
                ChangesLanded::NotYet,
                opens,
            )));
        }
        if kept.plan.generator == SYNC_GENERATOR {
            return self.apply_sync(wired, kept, reply);
        }
        if self.client.can_apply_edits() && kept.plan.fix.is_some() {
            return self.land_in_the_editor(kept, opens, reply);
        }
        if self.client.can_apply_edits() {
            return self.land_generation(wired, kept, opens, reply);
        }
        self.client
            .say_once("cannot-edit", MessageType::INFO, CANNOT_EDIT);
        reply.send(Ok(self.applied(
            wired,
            kept.plan,
            ChangesLanded::NotYet,
            opens,
        )));
    }

    /// A sync's apply, split as a save's sync is (`split_landing`): (1) the region files not open are
    /// written to disk; (2) the open ones land as one edit, each tied to the version the plan
    /// read, and the reply waits for the editor's answer; (3) an open one with no version known
    /// is left for its finding. The reply's `changed` names every file synced; a refused edit is
    /// a stop naming the file (the files written to disk stay: each change is only its block).
    fn apply_sync(self: &Arc<Self>, wired: &Wired, kept: KeptPlan, reply: Reply) {
        let split = self.split_landing(kept.plan, &kept.versions);
        let written = self
            .write_region_files(wired, split.on_disk)
            .map(|applied| applied.changed)
            .unwrap_or_default();
        if split.in_editor.files.is_empty() {
            return reply.send(Ok(synced_reply(&written, &written)));
        }
        self.send_edit(
            split.in_editor,
            kept.versions,
            move |server, plan, applied| {
                if !applied {
                    return reply.send(Ok(stop(&changed_since_text(&plan))));
                }
                let landed = server.record_landed_sync(plan);
                let changed: Vec<String> = written.iter().cloned().chain(landed).collect();
                reply.send(Ok(synced_reply(&changed, &written)));
            },
        );
    }

    /// Applies the plan (its changed files already landed by the editor, or not yet), publishes
    /// the marks of the changed and written files, opens the first hole this plan wrote (unless
    /// the apply asked not to), and says what was done. The reply's stops are this plan's holes only: a fix in a file an
    /// older generation left holes in walks none of those (they stay marked).
    pub(super) fn applied(
        &self,
        wired: &Wired,
        plan: Plan,
        landed: ChangesLanded,
        opens: FirstHole,
    ) -> Value {
        let applied = match apply_plan(&wired.apply_deps(), plan, landed) {
            Ok(applied) => applied,
            Err(e) => return stop(&format!("spellbook: {e:#}")),
        };
        if let Some((_, WriteRefused::Changed)) = &applied.refused
            && applied.changed.is_empty()
        {
            return stop(&changed_since_text(&applied.plan));
        }
        let stops = holes_this_plan_wrote(self.mark_files(wired, &applied), &applied.plan);
        if let (Some(first), FirstHole::Opened) = (stops.first(), opens) {
            self.client.show_document(
                &self.root.join(first["file"].as_str().unwrap_or_default()),
                serde_json::from_value(first["range"].clone()).ok(),
            );
        }
        self.client.refresh_code_lenses();
        self.say_begun(wired, &applied);
        applied_reply(&applied, stops)
    }

    /// Says what a start generator began, once a file it wrote reads as the new root.
    fn say_begun(&self, wired: &Wired, applied: &AppliedGeneration) {
        let Ok(Some(conventions)) = project_model_conventions(&wired.project.root) else {
            return;
        };
        let loaded = loaded_sequences(&wired.sequences);
        let view = self.view_as_edited(wired);
        let said = begun_after_apply(
            &as_refs(&loaded),
            applied,
            &view,
            &wired.shapes,
            &conventions,
        );
        if let Some(sentence) = said {
            self.client.say(MessageType::INFO, &sentence);
        }
    }

    /// Publishes the marks and findings of each changed then written file, the changed ones
    /// read as the plan left them; returns the holes as tab stops, the files in that order and
    /// each file's holes by line then column.
    fn mark_files(&self, wired: &Wired, applied: &AppliedGeneration) -> Vec<Value> {
        let planned_view = PlannedView::new(&wired.view, changed_texts(&applied.plan));
        let mut stops = Vec::new();
        for file in applied.changed.iter().chain(&applied.written) {
            let mut diagnostics = file_diagnostics_over(wired, &planned_view, Path::new(file));
            stops.append(&mut diagnostics.stops);
            self.publish(file, diagnostics);
        }
        stops
    }
}

/// Whether an apply opens the first hole it wrote in the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FirstHole {
    Opened,
    LeftClosed,
}

impl FirstHole {
    /// What the apply's second argument asks: `{ "open_first_hole": false }` leaves it closed;
    /// anything else (or nothing) opens it.
    fn asked(options: Option<&Value>) -> FirstHole {
        match options.and_then(|options| options.get("open_first_hole")) {
            Some(Value::Bool(false)) => FirstHole::LeftClosed,
            _ => FirstHole::Opened,
        }
    }
}

/// What `spellbook.model` found for what was asked.
enum ModelAnswer<'f> {
    Read(&'f Aggregate),
    NotAnAggregate { path: String, why: String },
    Stop(String),
}

/// The aggregate asked for: by path when the text is one (it holds a `/` or a `.`, which a
/// root's name never does), else by name.
fn model_answer<'f>(found: &'f FoundAggregates, asked: &str) -> ModelAnswer<'f> {
    if asked.contains(['/', '\\', '.']) {
        return match found.at_path(Path::new(asked)) {
            Ok(aggregate) => ModelAnswer::Read(aggregate),
            Err(why) => ModelAnswer::NotAnAggregate {
                path: asked.to_string(),
                why: not_an_aggregate_text(&why),
            },
        };
    }
    match found.named(asked) {
        Ok(aggregate) => ModelAnswer::Read(aggregate),
        Err(why) => ModelAnswer::Stop(found.name_stop_sentence(asked, &why)),
    }
}

impl ModelAnswer<'_> {
    fn reply(&self) -> Value {
        match self {
            ModelAnswer::Read(aggregate) => json!({
                "aggregate": aggregate.json(),
                "lines": read_back_text(aggregate),
                "problems": problem_lines(aggregate),
            }),
            ModelAnswer::NotAnAggregate { path, why } => {
                json!({ "not_aggregate": why, "path": path })
            }
            ModelAnswer::Stop(sentence) => stop(sentence),
        }
    }

    /// What the server shows when asked to: the screen and its problems, or the sentence.
    fn message(&self) -> String {
        match self {
            ModelAnswer::Read(aggregate) => read_back_with_problems(aggregate).join("\n"),
            ModelAnswer::NotAnAggregate { path, why } => format!("{path}: {why}"),
            ModelAnswer::Stop(sentence) => sentence.clone(),
        }
    }
}

/// The stops of the holes `plan` wrote, in their order; the holes of earlier generations in the
/// same files are left out.
///
/// Example: a use-port fix that changes `close_table__test.py`, where the `command` generator
/// left `todo_field`, has no stops of its own, so the editor opens no hole.
fn holes_this_plan_wrote(stops: Vec<Value>, plan: &Plan) -> Vec<Value> {
    stops
        .into_iter()
        .filter(|stop| stop["generation"] == plan.id.as_str())
        .collect()
}

/// The text the plan leaves in each changed file, by path.
fn changed_texts(plan: &Plan) -> BTreeMap<String, String> {
    plan.changed_files()
        .into_iter()
        .map(|file| (file.path.clone(), file.text.clone()))
        .collect()
}

/// What a sync's apply did, in the shape of any apply's reply: only files changed (those
/// written to disk among them), no holes.
fn synced_reply(changed: &[String], saved_to_disk: &[String]) -> Value {
    json!({
        "changed": changed,
        "saved_to_disk": saved_to_disk,
        "written": [],
        "skipped": [],
        "refused": Value::Null,
        "holes": [],
        "first": Value::Null,
        "stops": [],
    })
}

/// What apply did, as the plugin reads it.
fn applied_reply(applied: &AppliedGeneration, stops: Vec<Value>) -> Value {
    let refused = applied
        .refused
        .as_ref()
        .map(|(path, why)| json!({ "path": path, "why": write_refused_text(why) }));
    json!({
        "changed": applied.changed,
        "saved_to_disk": applied.saved_to_disk,
        "written": applied.written,
        "skipped": applied.skipped,
        "refused": refused,
        "holes": applied.plan.holes,
        "first": first_of(&stops),
        "stops": stops,
    })
}

/// The first stop's file and line (from 1), for an older plugin that reads `first`.
fn first_of(stops: &[Value]) -> Value {
    stops.first().map_or(Value::Null, |stop| {
        let line = stop["range"]["start"]["line"].as_u64().unwrap_or(0) + 1;
        json!({ "file": stop["file"], "line": line })
    })
}

/// A fix's plan, or the stop to reply with (the rules that do not load, a finding gone, a fix
/// already applied).
fn planned_fix(wired: &Wired, fix: &FixArgument, given: &Given) -> Result<Plan, Value> {
    let checking = wired
        .checking()
        .map_err(|problem| stop(&format!("spellbook: {problem}")))?;
    let at = FindingAt {
        file: fix.file.clone(),
        line: fix.line,
        rule: fix.rule.clone(),
        index: fix.index,
    };
    plan_fix(&checking.fix_deps(), &at, given).map_err(|why| plan_stop_reply(&why))
}

fn generator_named(wired: &Wired, name: &str) -> Result<Generator, String> {
    match wired.generators.named(name) {
        Some(Ok(generator)) => Ok(generator),
        Some(Err(problem)) => Err(problem.to_string()),
        None => Err(format!(
            "no generator named {name} (spellbook list shows them)"
        )),
    }
}

/// A stop reply: the sentence, and for a missing input which one and what it may be.
fn plan_stop_reply(why: &PlanStop) -> Value {
    match why {
        PlanStop::Input(input_stop) => input_stop_reply(input_stop),
        other => stop(&plan_stop_text(other)),
    }
}

fn input_stop_reply(why: &InputStop) -> Value {
    json!({
        "stop": input_stop_text(why),
        "input": why.input(),
        "choices": why.choices(),
    })
}

/// A form as `spellbook.form` and `spellbook.formEdit` reply with it.
fn edited_form_reply(form: EditedForm) -> Value {
    json!({
        "given": form.given.json(),
        "inputs": form.inputs,
        "plan_inputs": form.plan_inputs,
    })
}

/// The editor's current file, relative to the root; none when it is left out or null.
fn here_argument(arguments: &[Value], at: usize) -> Option<PathBuf> {
    arguments.get(at).and_then(Value::as_str).map(PathBuf::from)
}

pub(super) fn stop(sentence: &str) -> Value {
    json!({ "stop": sentence })
}

/// `run spellbook new persistence --set root=Workout`: the step as a command line.
fn open_step_text(generator: &str, given: &Given) -> String {
    let sets: String = given
        .0
        .iter()
        .map(|(name, value)| format!(" --set {name}={value}"))
        .collect();
    format!("run spellbook new {generator}{sets}")
}

pub(super) fn text_argument(arguments: &[Value], at: usize) -> Result<String, ResponseError> {
    arguments
        .get(at)
        .and_then(Value::as_str)
        .map(String::from)
        .ok_or_else(|| invalid(format!("argument {} should be text", at + 1)))
}

/// The finding a fix answers, as `plan`'s third argument names it: its file (relative to the
/// root, with `/`), its line (from 1), its rule, which of the rule's fixes (from 1), and the
/// document's version the editor knows.
///
/// Example: `{ "file": "src/bistro/booking/commands/close_table.txt", "line": 4, "rule":
/// "commands-use-ports", "index": 1, "version": 7 }`.
#[derive(Debug, Deserialize)]
struct FixArgument {
    file: String,
    line: u32,
    rule: Option<String>,
    index: usize,
    version: Option<i32>,
}

/// The fix argument; none when it is left out, null, or an empty Lua table.
fn fix_argument(arguments: &[Value], at: usize) -> Result<Option<FixArgument>, ResponseError> {
    match arguments.get(at) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) if items.is_empty() => Ok(None),
        Some(fix) => serde_json::from_value(fix.clone())
            .map(Some)
            .map_err(|e| invalid(format!("argument {} should be the fix: {e}", at + 1))),
    }
}

/// The inputs given so far: an object of text. An empty Lua table arrives as an empty list,
/// which is no inputs.
fn given_argument(arguments: &[Value], at: usize) -> Given {
    let pairs: BTreeMap<String, String> = arguments
        .get(at)
        .and_then(Value::as_object)
        .map(|object| {
            object
                .iter()
                .map(|(name, value)| {
                    let text = value
                        .as_str()
                        .map_or_else(|| value.to_string(), String::from);
                    (name.clone(), text)
                })
                .collect()
        })
        .unwrap_or_default();
    Given(pairs)
}

pub(super) fn invalid(why: impl ToString) -> ResponseError {
    ResponseError {
        code: ErrorCode::InvalidParams as i32,
        message: why.to_string(),
        data: None,
    }
}
