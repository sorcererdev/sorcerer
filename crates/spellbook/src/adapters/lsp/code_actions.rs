//! The code actions: a finding's fixes as quick fixes, what the lightbulb (VS Code) and
//! `vim.lsp.buf.code_action()` (Neovim) list on a line with a spellbook finding; then, anywhere
//! in a file `model.toml`'s `roots` matches, "what I read" in its aggregate, and for an
//! aggregate the sequence over it: what to do next first, then each step of each flow with
//! where it stands, then each other generator that takes a root. All opened with this one.
//!
//! The sequence's lines need the status of every root in the project, so they are built only
//! when the person opens the menu (or the editor sends no trigger kind). An editor that asks
//! on its own, on every cursor move, gets "what I read" and a plain line for each generator
//! that takes a root, read from the file alone.
//!
//! The server only offers and carries the facts. A fix's command, `spellbook.fix`, is the
//! editor's own (it is not in `executeCommandProvider`): the editor asks for the inputs still
//! missing, then plans with `spellbook.plan` and applies with `spellbook.apply`. The model's
//! command, `spellbook.model`, is the server's, so VS Code runs it with no code of its own and
//! the server shows the screen as a message; Neovim registers its own handler and draws it. A
//! step's command, `spellbook.open`, is the same: Neovim opens its window on the generator, and
//! the server answers VS Code with the command line to run.

use lsp_server::ResponseError;
use lsp_types::{
    CodeAction, CodeActionKind, CodeActionOrCommand, CodeActionParams, CodeActionTriggerKind,
    Command, Range,
};
use serde_json::{Value, json};
use sorcerer_lsp::path_of;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sorcerer_core::adapters::project_tests::ProjectTests;
use sorcerer_core::domain::project_tests::tests_for_place::Role;

use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::domain::project::Project;

use super::Server;
use super::commands::{MODEL, NEXT, OPEN, TEST, TESTS_FOR, invalid};
use super::findings::finding_mark;
use super::project_paths::project_relative;
use crate::adapters::checking::Checking;
use crate::adapters::generator_dir::project_model_conventions;
use crate::adapters::sequence_dir::checks_trusted;
use crate::adapters::wiring::Wired;
use crate::domain::aggregate::NotAnAggregate;
use crate::domain::finding::{Finding, is_kept_by_sync};
use crate::domain::model_conventions::ModelConventions;
use crate::domain::step_status::{Enter, RootStatus, StepWithHoles, Trusted};
use crate::ports::generators::Generators;
use crate::usecases::find_aggregates::{RootInFile, is_under_roots, root_in_file};
use crate::usecases::fixes_for::{FixOffer, built_in_fix_offer, fixes_for};
use crate::usecases::planned_view::PlannedView;

/// The client command a fix's action runs.
pub(super) const FIX: &str = "spellbook.fix";

impl Server {
    /// `textDocument/codeAction`: the quick fixes on the range's lines first, then the model
    /// action of the file. Nothing when spellbook cannot run in the project (not trusted, turned
    /// off).
    ///
    /// Example: on `import sqlite3` in bistro's `close_table.py`, two actions, `spellbook: Use a
    /// port the service has` (preferred) and `spellbook: Add a port and use it`; anywhere in
    /// sisyphus's `workout.rs`, `Spellbook: what I read in Workout`.
    pub(super) fn code_actions(&self, params: Value) -> Result<Value, ResponseError> {
        let params: CodeActionParams = serde_json::from_value(params).map_err(invalid)?;
        let Some(path) = path_of(&params.text_document.uri) else {
            return Ok(json!([]));
        };
        let findings = self.findings_to_fix(&params, &path);
        let Ok(project) = (self.cfg.open)(&self.root) else {
            return Ok(json!([]));
        };
        let model_file = model_file_to_read(&project, &params, &path);
        let tests = self.test_actions(&project, &params, &path);
        // Editors ask on every cursor move: the whole wiring is built only when there is
        // something to offer.
        if findings.is_empty() && model_file.is_none() {
            return Ok(json!(tests));
        }
        let Ok(wired) = self.wired_from(project) else {
            return Ok(json!([]));
        };
        let fixes = fix_actions(&wired, &findings);
        let reading = model_file
            .map(|(file, conventions)| {
                self.model_actions_of(&wired, &file, &conventions, person_asked(&params))
            })
            .unwrap_or_default();
        Ok(json!([fixes, reading, tests].concat()))
    }

    /// In a file whose language pairs it with tests: test here, test this file, and go to the
    /// tests (from a test file, go to the code). Read from the tables alone, nothing parsed;
    /// none in a project not trusted with its `[test]` commands as they are now.
    fn test_actions(
        &self,
        project: &Project,
        params: &CodeActionParams,
        path: &Path,
    ) -> Vec<CodeActionOrCommand> {
        if !model_action_wanted(params)
            || checks_trusted(self.cfg.trust.as_ref(), project) == Trusted::No
        {
            return Vec::new();
        }
        let Some(file) = project_relative(project, path) else {
            return Vec::new();
        };
        let tests = ProjectTests::new(Arc::new(project.clone()), self.cfg.cache.clone());
        let Ok(role) = tests.role_of(&file) else {
            return Vec::new();
        };
        let at = json!({
            "uri": params.text_document.uri.as_str(),
            "position": params.range.start,
        });
        let with = |extra: Value| {
            let mut argument = at.clone();
            if let (Some(argument), Value::Object(extra)) = (argument.as_object_mut(), extra) {
                argument.extend(extra);
            }
            argument
        };
        let go_to = match role {
            Role::Tests { .. } => GO_TO_THE_CODE,
            Role::Code { .. } | Role::Both => GO_TO_TESTS,
        };
        vec![
            command_action(TEST_HERE, TEST, vec![with(json!({ "scope": "here" }))]),
            command_action(TEST_THIS_FILE, TEST, vec![with(json!({ "scope": "file" }))]),
            command_action(go_to, TESTS_FOR, vec![at.clone()]),
        ]
    }

    /// The findings published on the range's lines; none when the editor asked only for other
    /// kinds.
    fn findings_to_fix(&self, params: &CodeActionParams, path: &Path) -> Vec<Finding> {
        if !quick_fixes_wanted(params) {
            return Vec::new();
        }
        findings_on_lines(self.published_findings(path), &params.range)
    }

    /// "What I read" in the aggregate of a file `roots` matches, or "why it is not read as an
    /// aggregate", read from the files as the editor has them; for an aggregate, the next step
    /// before it and the sequence's steps after it when the person asked (`with_the_sequence`),
    /// else, or when no status can be made, a plain line for each generator that takes a root.
    fn model_actions_of(
        &self,
        wired: &Wired,
        file: &Path,
        conventions: &ModelConventions,
        with_the_sequence: bool,
    ) -> Vec<CodeActionOrCommand> {
        let documents = self.editor_documents(wired);
        let view = PlannedView::new(&wired.view, documents.texts);
        let Some(read) = root_in_file(&view, &wired.shapes, conventions, file) else {
            return Vec::new();
        };
        let Ok(root) = &read else {
            return vec![model_action(file, read)];
        };
        let status = with_the_sequence
            .then(|| self.status_of_root_file(wired, file))
            .flatten();
        let Some((_, status)) = status else {
            let plain = generator_actions(wired, &root.name, &root.name, |_| false);
            return std::iter::once(model_action(file, read))
                .chain(plain)
                .collect();
        };
        let next = next_action(&status);
        let steps = step_actions(wired, &root.name, &status);
        next.into_iter()
            .chain(std::iter::once(model_action(file, read)))
            .chain(steps)
            .collect()
    }
}

/// The file, relative to the project, and the conventions, when the editor wants the model
/// action and `roots` matches the file (and no `exclude` does), whatever the range. `None` in any
/// other file, in a project without `model.toml`, or when the editor asked only for other kinds.
fn model_file_to_read(
    project: &Project,
    params: &CodeActionParams,
    path: &Path,
) -> Option<(PathBuf, ModelConventions)> {
    if !model_action_wanted(params) {
        return None;
    }
    let file = project_relative(project, path)?;
    let conventions = project_model_conventions(&project.root).ok()??;
    is_under_roots(&conventions, &file).then_some((file, conventions))
}

/// Whether the person opened the menu, rather than the editor asking on its own after a cursor
/// move: the trigger kind is `Invoked`, or the editor sent none (an old one).
fn person_asked(params: &CodeActionParams) -> bool {
    params.context.trigger_kind != Some(CodeActionTriggerKind::AUTOMATIC)
}

/// Whether the editor wants the model action: it named no kinds, or the empty kind or `source`.
fn model_action_wanted(params: &CodeActionParams) -> bool {
    params.context.only.as_ref().is_none_or(|kinds| {
        kinds
            .iter()
            .any(|kind| kind.as_str().is_empty() || kind == &CodeActionKind::SOURCE)
    })
}

/// The model action of a file: its command reads the file and shows what was read.
fn model_action(file: &Path, read: Result<RootInFile, NotAnAggregate>) -> CodeActionOrCommand {
    let written = forward_slashes(file);
    let title = match read {
        Ok(root) => what_i_read_title(&root.name),
        Err(_) => why_not_read_title(file),
    };
    CodeActionOrCommand::CodeAction(CodeAction {
        title: title.clone(),
        kind: Some(CodeActionKind::EMPTY),
        command: Some(Command {
            title,
            command: MODEL.into(),
            arguments: Some(vec![json!(written), json!(true)]),
        }),
        ..CodeAction::default()
    })
}

/// What to do next on the root, titled with the status's sentence. When it is a form, the
/// action opens the form with `spellbook.open [generator, given, true]`, so an editor older
/// than `spellbook.next` still opens its window; anything else runs `spellbook.next [root]`.
/// None when the status names no next step.
///
/// Example: `Stash: step 1 of 2 · next: Peek` runs `spellbook.open ["peek", { "root":
/// "Workout" }, true]`; `Stash: 1 of 2 · Peek: 1 hole open` runs `spellbook.next ["Workout"]`.
fn next_action(status: &RootStatus) -> Option<CodeActionOrCommand> {
    let (next, root) = (status.next.as_ref()?, status.root.as_ref()?);
    Some(match &next.action {
        Enter::Form { generator, given } => command_action(
            &next.text,
            OPEN,
            vec![json!(generator), json!(given), json!(true)],
        ),
        _ => command_action(&next.text, NEXT, vec![json!(root)]),
    })
}

/// The steps over a root, after the next action and what was read: each step of each flow with
/// a generator, in the flows' order, with where it stands (`Stash: Stow for Workout (step 2 of 2)
/// · waits for step 1`), the step the next action opens as a form left out; then each
/// generator that takes a root and is no flow's step, as `Spellbook: Verbs for Workout`.
fn step_actions(wired: &Wired, root: &str, status: &RootStatus) -> Vec<CodeActionOrCommand> {
    let given = status.root.as_deref().unwrap_or(root);
    let opened_by_next = match status.next.as_ref().map(|next| &next.action) {
        Some(Enter::Form { generator, .. }) => Some(generator.as_str()),
        _ => None,
    };
    let in_flows = status.flows.iter().flat_map(|flow| {
        let total = flow.steps.len();
        flow.steps.iter().filter_map(move |step| {
            let generator = step.generator.as_deref()?;
            let is_next = step.status != "done" && opened_by_next == Some(generator);
            let title = flow_step_title(&flow.name, step, root, total);
            (!is_next).then(|| open_action(&title, generator, &flow.input, given))
        })
    });
    let outside_flows = generator_actions(wired, root, given, |id| is_step_of_a_flow(status, id));
    in_flows.chain(outside_flows).collect()
}

/// A line for each generator that takes a root, but those `left_out` names by id, as
/// `Spellbook: Verbs for Workout`; each opens the generator with `given` as the root.
fn generator_actions(
    wired: &Wired,
    root: &str,
    given: &str,
    left_out: impl Fn(&str) -> bool,
) -> Vec<CodeActionOrCommand> {
    wired
        .generators
        .all()
        .into_iter()
        .flatten()
        .filter(|generator| !left_out(&generator.id))
        .filter_map(|generator| {
            let (input, _) = generator.inputs.iter().find(|(_, input)| input.is_root())?;
            let title = step_title(&generator.name, root);
            Some(open_action(&title, &generator.id, input, given))
        })
        .collect()
}

fn is_step_of_a_flow(status: &RootStatus, generator: &str) -> bool {
    status
        .flows
        .iter()
        .flat_map(|flow| &flow.steps)
        .any(|step| step.generator.as_deref() == Some(generator))
}

/// One step: `spellbook.open [generator, { <root input>: root }, true]`; the `true` asks the
/// server, when the editor sends it there, to show the command line.
fn open_action(title: &str, generator: &str, input: &str, root: &str) -> CodeActionOrCommand {
    CodeActionOrCommand::CodeAction(CodeAction {
        title: title.to_string(),
        kind: Some(CodeActionKind::EMPTY),
        command: Some(Command {
            title: title.to_string(),
            command: OPEN.into(),
            arguments: Some(vec![json!(generator), json!({ input: root }), json!(true)]),
        }),
        ..CodeAction::default()
    })
}

/// An action that runs one of the server's commands with these arguments.
fn command_action(title: &str, command: &str, arguments: Vec<Value>) -> CodeActionOrCommand {
    CodeActionOrCommand::CodeAction(CodeAction {
        title: title.to_string(),
        kind: Some(CodeActionKind::EMPTY),
        command: Some(Command {
            title: title.to_string(),
            command: command.into(),
            arguments: Some(arguments),
        }),
        ..CodeAction::default()
    })
}

/// The test actions' titles: the editors' keys run them by these.
pub(super) const TEST_HERE: &str = "spellbook: Test here";
pub(super) const TEST_THIS_FILE: &str = "spellbook: Test this file";
pub(super) const GO_TO_TESTS: &str = "spellbook: Go to tests";
pub(super) const GO_TO_THE_CODE: &str = "spellbook: Go to the code";

fn step_title(generator: &str, root: &str) -> String {
    format!("Spellbook: {generator} for {root}")
}

/// `Stash: Stow for Workout (step 2 of 2) · waits for step 1`; a done step ends ` · done`, one
/// that is neither done nor waiting ends after the number.
fn flow_step_title(flow: &str, step: &StepWithHoles, root: &str, total: usize) -> String {
    let name = &step.name;
    let number = step.number;
    let state = match step.status {
        "done" => " \u{b7} done".to_string(),
        "waits" => step
            .notes
            .first()
            .map(|waits| format!(" \u{b7} {waits}"))
            .unwrap_or_default(),
        _ => String::new(),
    };
    format!("{flow}: {name} for {root} (step {number} of {total}){state}")
}

fn what_i_read_title(root: &str) -> String {
    format!("Spellbook: what I read in {root}")
}

fn why_not_read_title(file: &Path) -> String {
    let name = file
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("Spellbook: why {name} is not read as an aggregate")
}

/// Whether the editor wants quick fixes: it named no kinds, or one that a quick fix is.
fn quick_fixes_wanted(params: &CodeActionParams) -> bool {
    params.context.only.as_ref().is_none_or(|kinds| {
        kinds.iter().any(|kind| {
            let kind = kind.as_str();
            kind.is_empty() || CodeActionKind::QUICKFIX.as_str().starts_with(kind)
        })
    })
}

/// The findings whose line is within the range (lines from 1, the range's from 0).
fn findings_on_lines(findings: Vec<Finding>, range: &Range) -> Vec<Finding> {
    findings
        .into_iter()
        .filter(|finding| {
            let row = finding.line.saturating_sub(1);
            range.start.line <= row && row <= range.end.line
        })
        .collect()
}

/// Each finding's fixes as actions, in the findings' order; only the very first is preferred, so
/// `ctrl+.` and `<leader>mf` land on one.
fn fix_actions(wired: &Wired, findings: &[Finding]) -> Vec<CodeActionOrCommand> {
    if findings.is_empty() {
        return Vec::new();
    }
    let Ok(checking) = wired.checking() else {
        return Vec::new();
    };
    findings
        .iter()
        .flat_map(|finding| {
            offers_for(wired, &checking, finding)
                .into_iter()
                .map(|offer| (finding.clone(), offer))
                .collect::<Vec<_>>()
        })
        .enumerate()
        .map(|(at, (finding, offer))| {
            CodeActionOrCommand::CodeAction(fix_action(&finding, offer, at == 0))
        })
        .collect()
}

/// A finding's fixes: a region's built-in sync, or its rule's own.
fn offers_for(wired: &Wired, checking: &Checking, finding: &Finding) -> Vec<FixOffer> {
    if is_kept_by_sync(finding) {
        return built_in_fix_offer(finding).into_iter().collect();
    }
    let Some(rule) = checking.rules.iter().find(|rule| rule.id == finding.rule) else {
        return Vec::new();
    };
    fixes_for(
        &wired.input_sources(),
        &wired.generators,
        &wired.project.root,
        rule,
        &finding.file,
        &finding.node_text,
    )
}

/// One fix as a quick fix whose command carries what the editor needs to plan it.
fn fix_action(finding: &Finding, offer: FixOffer, preferred: bool) -> CodeAction {
    CodeAction {
        title: format!("spellbook: {}", offer.label),
        kind: Some(CodeActionKind::QUICKFIX),
        diagnostics: Some(vec![finding_mark(finding)]),
        is_preferred: preferred.then_some(true),
        command: Some(Command {
            title: offer.label.clone(),
            command: FIX.into(),
            arguments: Some(vec![fix_argument(finding, offer)]),
        }),
        ..CodeAction::default()
    }
}

/// The argument of `spellbook.fix`: the generator, the inputs the finding settles, the inputs
/// still to ask, and the finding the fix answers. `version` is left for the editor to fill with
/// the document's version when it runs the command (a sync's plan takes the versions the server
/// was last told instead).
///
/// Example: `{ generator: "use-port", inputs: { app: "bistro", … }, missing: ["port"], fix: {
/// file: "src/bistro/booking/commands/close_table.txt", line: 4, rule: "commands-use-ports",
/// index: 1, label: "Use a port the service has", version: null } }`.
fn fix_argument(finding: &Finding, offer: FixOffer) -> Value {
    json!({
        "generator": offer.generator,
        "inputs": offer.inputs,
        "missing": offer.missing,
        "fix": {
            "file": finding.file,
            "line": finding.line,
            "rule": finding.rule,
            "index": offer.index,
            "label": offer.label,
            "version": Value::Null,
        },
    })
}

#[cfg(test)]
mod tests {
    use lsp_types::Position;

    use super::*;
    use crate::domain::rule::Severity;

    fn finding(line: u32) -> Finding {
        Finding {
            region: None,
            rule: "r".into(),
            file: "a.txt".into(),
            line,
            severity: Severity::Warn,
            message: "m".into(),
            fingerprint: "f".into(),
            node_text: "x".into(),
            existing: false,
        }
    }

    #[test]
    fn a_finding_is_on_the_range_when_its_line_is() {
        let range = Range::new(Position::new(3, 0), Position::new(4, 0));
        let lines: Vec<u32> =
            findings_on_lines(vec![finding(3), finding(4), finding(5), finding(6)], &range)
                .iter()
                .map(|finding| finding.line)
                .collect();
        assert_eq!(lines, [4, 5]);
    }

    #[test]
    fn the_editor_may_ask_for_quick_fixes_by_a_wider_kind() {
        let wanting = |only: Option<Vec<&str>>| {
            let params: CodeActionParams = serde_json::from_value(json!({
                "textDocument": { "uri": "file:///a.txt" },
                "range": { "start": { "line": 0, "character": 0 },
                           "end": { "line": 0, "character": 0 } },
                "context": { "diagnostics": [], "only": only },
            }))
            .unwrap();
            quick_fixes_wanted(&params)
        };
        assert!(wanting(None));
        assert!(wanting(Some(vec!["quickfix"])));
        assert!(!wanting(Some(vec!["refactor"])));
        assert!(!wanting(Some(vec!["quickfix.other"])));
    }
}
