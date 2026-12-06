//! A sequence in the editor: `spellbook.status` answers a root's status (its steps in every
//! sequence, and every root's progress), `spellbook.steps` a root's checklist in one sequence,
//! and `spellbook.check` runs one step's check on a thread of its own (only in a project on the
//! user's trust list, trusted with its check commands as they are now, and one check per root at
//! a time), then answers the checklist again.

use std::path::Path;
use std::sync::Arc;

use lsp_server::ResponseError;
use lsp_types::{MessageType, Position, Range};
use serde_json::{Value, json};
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::domain::project::Project;
use sorcerer_core::ports::view::CodebaseView;
use sorcerer_lsp::Reply;

use super::commands::{invalid, stop, text_argument};
use super::project_paths::project_relative;
use super::{NOT_TRUSTED, Server, lock};
use crate::adapters::process_check_runner::ProcessCheckRunner;
use crate::adapters::sequence_dir::checks_trusted;
use crate::adapters::wiring::Wired;
use crate::domain::aggregate_record::CheckResult;
use crate::domain::sequence::{Sequence, no_sequence_text};
use crate::domain::step_status::{Checklist, Enter, RootStatus, Trusted, status_text};
use crate::ports::sequences::Sequences;
use crate::usecases::choices_for::InputSources;
use crate::usecases::root_status::{IfNoRootInFile, StatusAsked, root_status};
use crate::usecases::run_check::{CheckDeps, CheckRan, CheckStop, check_stop_text, run_check};
use crate::usecases::sequence_status::sequence_status;

impl Server {
    /// `[sequence, root]` or `[sequence]`: the root's checklist (the first root's when none is
    /// given, so the window can open before the person picks one), from the files as the editor
    /// has them. Every reply lists the roots, for the window's root picker.
    pub(super) fn steps(&self, wired: &Wired, arguments: &[Value]) -> Result<Value, ResponseError> {
        let id = text_argument(arguments, 0)?;
        let root = match arguments.get(1) {
            None | Some(Value::Null) => None,
            Some(_) => Some(text_argument(arguments, 1)?),
        };
        Ok(match sequence_named(wired, &id) {
            Ok(sequence) => match self.checklist(wired, &sequence, root.as_deref()) {
                Ok(checklist) => json!(checklist),
                Err(sentence) => stop(&sentence),
            },
            Err(sentence) => stop(&sentence),
        })
    }

    /// `[root, file]`, each a string or null (or left out): the status of the root named, else
    /// of the root the file (absolute, or from the project's root) belongs to, else of the root
    /// worked on last; from the files and records as the editor has them. Asking writes
    /// nothing.
    pub(super) fn status(
        &self,
        wired: &Wired,
        arguments: &[Value],
    ) -> Result<Value, ResponseError> {
        let asked = StatusAsked {
            root: optional_text_argument(arguments, 0)?,
            file: optional_text_argument(arguments, 1)?
                .map(|file| from_the_project_root(&wired.project, &file)),
            if_no_root_in_file: IfNoRootInFile::ShowAnother,
        };
        Ok(match self.status_asked(wired, &asked) {
            Ok(status) => json!(status),
            Err(sentence) => stop(&sentence),
        })
    }

    /// The status asked for, over the files and records as the editor has them.
    pub(super) fn status_asked(
        &self,
        wired: &Wired,
        asked: &StatusAsked,
    ) -> Result<RootStatus, String> {
        let view = self.view_as_edited(wired);
        let records = self.records_as_edited(wired);
        let sources = InputSources::new(&view, &wired.shapes, &records);
        let deps = wired.status_deps(&sources);
        let sequences = wired.sequences.all();
        root_status(&deps, &sequences, asked, self.checks_trusted(wired))
    }

    /// `[root, what?]`: what the editor would do next on the root, done by the server, for an
    /// editor with no handler of its own: the status's `next.do`, or with `what` `"status"` the
    /// status itself. A form is the command line to run, a file or a hole is opened, a check
    /// is run as `spellbook.check` runs it, a sentence is said, a status is shown as text. A
    /// root that does not read, or has nothing to do next, is a `stop`.
    ///
    /// Example: `["Workout"]` while Peek is not started shows `run spellbook new peek --set
    /// root=Workout` and answers `{ message }`.
    pub(super) fn next(self: &Arc<Self>, wired: &Wired, arguments: &[Value], reply: Reply) {
        let asked = match next_asked(arguments) {
            Ok(asked) => asked,
            Err(e) => return reply.send(Err(e)),
        };
        let status = StatusAsked {
            root: Some(asked.root.clone()),
            file: None,
            if_no_root_in_file: IfNoRootInFile::ShowAnother,
        };
        let status = match self.status_asked(wired, &status) {
            Ok(status) => status,
            Err(sentence) => return reply.send(Ok(self.stopped(&sentence, MessageType::WARNING))),
        };
        match to_do_next(&asked, &status) {
            Ok(Enter::Check { root, .. }) if lock(&self.checking).contains(&root) => {
                let said = self.stopped(&already_checking_text(&root), MessageType::WARNING);
                reply.send(Ok(said))
            }
            Ok(Enter::Check {
                sequence,
                root,
                step,
            }) => self.check(wired, &[json!(sequence), json!(root), json!(step)], reply),
            Ok(enter) => reply.send(self.entered(wired, enter, &status)),
            Err(sentence) => reply.send(Ok(self.stopped(&sentence, MessageType::INFO))),
        }
    }

    /// A stop, said to the editor as well as replied: an editor with no handler for
    /// `spellbook.next` ignores the reply of a command.
    fn stopped(&self, sentence: &str, kind: MessageType) -> Value {
        self.client.say(kind, sentence);
        stop(sentence)
    }

    /// Does what the editor would, for every kind of `next.do` but a check.
    fn entered(
        &self,
        wired: &Wired,
        enter: Enter,
        status: &RootStatus,
    ) -> Result<Value, ResponseError> {
        match enter {
            Enter::Form { generator, given } => {
                self.open_step(&[json!(generator), json!(given), json!(true)])
            }
            Enter::File { path, line } => Ok(self.shown_file(wired, &path, line, 1)),
            Enter::Hole { path, line, column } => Ok(self.shown_file(wired, &path, line, column)),
            Enter::Say(sentence) => {
                self.client.say(MessageType::INFO, &sentence);
                Ok(json!({ "message": sentence }))
            }
            Enter::Status { .. } => {
                self.client
                    .say(MessageType::INFO, &status_text(status).join("\n"));
                Ok(json!({ "status": status }))
            }
            Enter::Check { .. } => Ok(json!({})),
        }
    }

    /// Opens the file with the cursor at the line (from 1) and the column (characters, from 1;
    /// the editor is told it in UTF-16 units, read from the line as edited).
    fn shown_file(&self, wired: &Wired, path: &str, line: u32, column: usize) -> Value {
        let at = Position::new(
            line.saturating_sub(1),
            self.editor_column(wired, path, line, column),
        );
        self.client
            .show_document(&self.root.join(path), Some(Range::new(at, at)));
        json!({})
    }

    /// The column in UTF-16 units of the editor's protocol: the characters before `column`
    /// (from 1) on the line, counted as the editor counts them. A line that cannot be read
    /// counts one unit a character.
    ///
    /// Example: for `rows: "🏋" TODO` and the column of `TODO` in characters (12), 13, as the
    /// emoji is two units.
    fn editor_column(&self, wired: &Wired, path: &str, line: u32, column: usize) -> u32 {
        let before = column.saturating_sub(1);
        let row = self
            .view_as_edited(wired)
            .text(Path::new(path))
            .ok()
            .and_then(|text| {
                text.lines()
                    .nth(usize::try_from(line.checked_sub(1)?).ok()?)
                    .map(str::to_string)
            });
        let units = match row {
            Some(row) => row.chars().take(before).map(char::len_utf16).sum(),
            None => before,
        };
        u32::try_from(units).unwrap_or(0)
    }

    /// `[sequence, root, step]`: runs the step's check (its number from 1) on a thread, then
    /// answers the checklist with the check's last lines when it failed (`output_tail`), or the
    /// reason it did not run (`problem`). A project not on the trust list gets the trust
    /// sentence as a stop, and nothing runs.
    pub(super) fn check(self: &Arc<Self>, wired: &Wired, arguments: &[Value], reply: Reply) {
        let asked = match check_asked(arguments) {
            Ok(asked) => asked,
            Err(e) => return reply.send(Err(e)),
        };
        if self.checks_trusted(wired) == Trusted::No {
            return reply.send(Ok(stop(NOT_TRUSTED)));
        }
        if !lock(&self.checking).insert(asked.root.clone()) {
            return reply.send(Ok(stop(&already_checking_text(&asked.root))));
        }
        self.client.refresh_code_lenses();
        let server = Arc::clone(self);
        std::thread::spawn(move || {
            let answer = server.checked(&asked);
            lock(&server.checking).remove(&asked.root);
            server.client.refresh_code_lenses();
            reply.send(Ok(answer));
        });
    }

    /// The check run and the checklist after it, as the reply.
    fn checked(&self, asked: &CheckAsked) -> Value {
        let wired = match self.wired_for_commands() {
            Ok(wired) => wired,
            Err(sentence) => return stop(&sentence),
        };
        let sequence = match sequence_named(&wired, &asked.sequence) {
            Ok(sequence) => sequence,
            Err(sentence) => return stop(&sentence),
        };
        let sources = wired.input_sources();
        let runner = ProcessCheckRunner {
            running: self.checks.clone(),
        };
        let deps = CheckDeps {
            runner: &runner,
            ..wired.check_deps(&sources)
        };
        let ran = run_check(&deps, &sequence, &asked.root, asked.step);
        if let Err(CheckStop::Root(sentence)) = &ran {
            return stop(sentence);
        }
        match self.checklist(&wired, &sequence, Some(&asked.root)) {
            Ok(checklist) => json!(with_check(checklist, ran)),
            Err(sentence) => stop(&sentence),
        }
    }

    /// The root's checklist over the files and records as the editor has them.
    fn checklist(
        &self,
        wired: &Wired,
        sequence: &Sequence,
        root: Option<&str>,
    ) -> Result<Checklist, String> {
        let view = self.view_as_edited(wired);
        let records = self.records_as_edited(wired);
        let sources = InputSources::new(&view, &wired.shapes, &records);
        let deps = wired.status_deps(&sources);
        sequence_status(&deps, sequence, root, self.checks_trusted(wired))
    }

    /// Whether the editor may run checks here: the project is on the user's trust list, with
    /// the check commands it holds now.
    fn checks_trusted(&self, wired: &Wired) -> Trusted {
        checks_trusted(self.cfg.trust.as_ref(), &wired.project)
    }
}

/// What `spellbook.check` was asked: the sequence, the root and the step's number (from 1).
struct CheckAsked {
    sequence: String,
    root: String,
    step: usize,
}

/// What `spellbook.next` was asked: the root (as a root input takes it) and what to do on it.
struct NextAsked {
    root: String,
    what: NextWhat,
}

/// `spellbook.next`'s second argument: `"status"` asks for the status, whatever comes next.
enum NextWhat {
    TheNextStep,
    TheStatus,
}

fn next_asked(arguments: &[Value]) -> Result<NextAsked, ResponseError> {
    let what = match arguments.get(1).and_then(Value::as_str) {
        Some("status") => NextWhat::TheStatus,
        _ => NextWhat::TheNextStep,
    };
    Ok(NextAsked {
        root: text_argument(arguments, 0)?,
        what,
    })
}

/// What to do: the status when it was asked for, else the status's next step; the sentence that
/// says so when the root has none.
fn to_do_next(asked: &NextAsked, status: &RootStatus) -> Result<Enter, String> {
    match (&asked.what, &status.next) {
        (NextWhat::TheStatus, _) => Ok(Enter::Status {
            root: asked.root.clone(),
        }),
        (NextWhat::TheNextStep, Some(next)) => Ok(next.action.clone()),
        (NextWhat::TheNextStep, None) => Err(nothing_next_text(&asked.root)),
    }
}

fn check_asked(arguments: &[Value]) -> Result<CheckAsked, ResponseError> {
    let step = arguments
        .get(2)
        .and_then(Value::as_u64)
        .and_then(|step| usize::try_from(step).ok())
        .ok_or_else(|| invalid("argument 2 must be the step's number, from 1"))?;
    Ok(CheckAsked {
        sequence: text_argument(arguments, 0)?,
        root: text_argument(arguments, 1)?,
        step,
    })
}

/// The argument at `index` as a text; `None` when it is null or left out.
fn optional_text_argument(
    arguments: &[Value],
    index: usize,
) -> Result<Option<String>, ResponseError> {
    match arguments.get(index) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => text_argument(arguments, index).map(Some),
    }
}

/// A file the editor names, as a path from the project's root with `/`: an absolute path is
/// made relative to the root (through its canonical path when it is on disk, else as written;
/// a file outside the project keeps its path, which no root covers); any other path is taken
/// as already from the root.
///
/// Example: `/home/me/sisyphus/src/main.rs` in the project `/home/me/sisyphus` is
/// `src/main.rs`.
fn from_the_project_root(project: &Project, file: &str) -> String {
    let path = Path::new(file);
    match path.is_absolute() {
        true => project_relative(project, path)
            .or_else(|| path.strip_prefix(&project.root).ok().map(Path::to_path_buf))
            .map(|relative| forward_slashes(&relative))
            .unwrap_or_else(|| file.to_string()),
        false => forward_slashes(path),
    }
}

fn sequence_named(wired: &Wired, id: &str) -> Result<Sequence, String> {
    match wired.sequences.named(id) {
        Some(Ok(sequence)) => Ok(sequence),
        Some(Err(problem)) => Err(problem.to_string()),
        None => Err(no_sequence_text(id)),
    }
}

/// The checklist with what the check said: its last lines when it failed, or why it did not
/// run.
fn with_check(checklist: Checklist, ran: Result<CheckRan, CheckStop>) -> Checklist {
    match ran {
        Ok(ran) if ran.result == CheckResult::Failed => Checklist {
            output_tail: Some(ran.output_tail),
            ..checklist
        },
        Ok(_) => checklist,
        Err(stop) => Checklist {
            problem: Some(check_stop_text(&stop)),
            ..checklist
        },
    }
}

// The commands' text.

/// `a check for Workout is running already: wait for it to end`.
fn already_checking_text(root: &str) -> String {
    format!("a check for {root} is running already: wait for it to end")
}

/// `nothing to do next on Workout`.
fn nothing_next_text(root: &str) -> String {
    format!("nothing to do next on {root}")
}
