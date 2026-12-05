//! The capabilities, the code actions on a line, and the commands they run.
//!
//! On a line: a region's actions (*Show code*, where its answer is: *Open the answer*, *Put
//! inline*, *Move to a note*; *Dismiss*, the offer or the two offers of an instruction that may
//! continue a finished task, *send this as your answer*, the four labels), a waiting question's options, a finished task's (*Show diff*, *Undo this
//! task*, *Keep this task*, *Show journal*) and a running task's *Stop this task* and *Show journal*.

use std::path::Path;
use std::sync::Arc;

use lsp_server::ResponseError;
use lsp_types::{
    CodeAction, CodeActionKind, CodeActionOrCommand, CodeActionProviderCapability, Command,
    ExecuteCommandOptions, ServerCapabilities,
};
use serde_json::{Value, json};
use sorcerer_lsp::path_of;

use crate::domain::continuing::{MayContinue, TaskOffer};
use crate::domain::log_text::{
    ContinuingNeedsJev, continues_offer_title, new_task_offer_title, offer_subject, offer_title,
    send_as_answer_title,
};
use crate::domain::placement::{Placement, ReplyPlace};
use crate::domain::region_record::{RegionRecord, ReplyVerdict};
use crate::domain::task::OpenQuestion;
use crate::domain::triage::Kind;
use sorcerer_core::domain::unit::Span;

use super::server_state::{Server, lock};

/// The commands the code actions run, and `lackey.taskState`, which an editor asks itself.
const COMMANDS: [&str; 20] = [
    "lackey.do",
    "lackey.continue",
    "lackey.sendAsAnswer",
    "lackey.openAnswer",
    "lackey.stop",
    "lackey.showDiff",
    "lackey.undo",
    "lackey.keep",
    "lackey.journal",
    "lackey.answer",
    "lackey.showCode",
    "lackey.putInline",
    "lackey.moveToNote",
    "lackey.dismiss",
    "lackey.label",
    "lackey.taskState",
    "lackey.answerQuestion",
    "lackey.sendAnswer",
    "lackey.goToQuestion",
    "lackey.dismissQuestion",
];

pub(super) fn capabilities() -> ServerCapabilities {
    ServerCapabilities {
        code_action_provider: Some(CodeActionProviderCapability::Simple(true)),
        execute_command_provider: Some(ExecuteCommandOptions {
            commands: COMMANDS.iter().map(|command| command.to_string()).collect(),
            ..ExecuteCommandOptions::default()
        }),
        ..ServerCapabilities::default()
    }
}

impl Server {
    /// The actions on the request's lines.
    pub(super) fn code_actions(&self, params: &Value) -> Result<Value, ResponseError> {
        let Some(path) = params
            .pointer("/textDocument/uri")
            .and_then(Value::as_str)
            .and_then(|uri| uri.parse().ok())
            .and_then(|uri| path_of(&uri))
        else {
            return Ok(json!([]));
        };
        let first = params
            .pointer("/range/start/line")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32
            + 1;
        let last = params
            .pointer("/range/end/line")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32
            + 1;
        let on_the_lines: Vec<(RegionRecord, u32)> = self
            .records_found(&path)
            .into_iter()
            .filter(|(_, start, end)| *start <= last && first <= *end)
            .map(|(record, start, end)| (record, end - start))
            .collect();
        let question_actions = self.question_actions(&path, first, last);
        let mut actions = self.regions_actions(&on_the_lines);
        if !question_actions.is_empty() {
            // a question's lines and the answer under it offer no new task, and one Dismiss,
            // the question's: the do-this key sends the answer there and must never start a
            // task with it instead, and the dismiss key must not have two to pick from
            actions.retain(|action| {
                ["lackey.do", "lackey.continue", "lackey.dismiss"]
                    .iter()
                    .all(|command| !runs(action, command))
            });
        }
        actions.extend(self.ask_actions(&path, first, last));
        actions.extend(question_actions);
        actions.extend(self.task_reply_actions(&path, first, last));
        for line in first..=last {
            for task in self.tasks_marked_at(&path, line) {
                actions.extend(task_actions(&task, &path));
                actions.push(action(
                    &self.keep_title(&task),
                    "lackey.keep",
                    json!([task]),
                ));
            }
        }
        if !self.open_questions().is_empty() {
            actions.push(action(
                "lackey: Go to lackey's question",
                "lackey.goToQuestion",
                json!([]),
            ));
        }
        if let Some(task) = self.running_task() {
            actions.push(action(
                "lackey: Stop this task",
                "lackey.stop",
                json!([task]),
            ));
            actions.push(action(
                "lackey: Show journal",
                "lackey.journal",
                json!([task]),
            ));
        }
        Ok(serde_json::to_value(actions).unwrap_or(json!([])))
    }

    /// The actions of the regions on the lines, each title once, so two regions on one line (a
    /// stub and the comment in it) do not offer two rows a person cannot tell apart:
    ///
    /// - *do this* for the offering region that spans the most lines (a stub holds its comment),
    ///   or the offers of [`Server::offer_actions`] when it may continue a finished task;
    /// - *send this as your answer* for a region Jev takes for the answer to an open question,
    ///   which then offers no task;
    /// - *Show code* for the first region with an answer, and the actions that move its
    ///   answer from where it is ([`placement_actions`]);
    /// - one *Dismiss* and one set of labels, for every region there.
    ///
    /// Each region comes with how many lines it spans beyond its first.
    fn regions_actions(&self, regions: &[(RegionRecord, u32)]) -> Vec<CodeActionOrCommand> {
        let mut actions = Vec::new();
        let answering = regions
            .iter()
            .find_map(|(record, _)| Some((record, self.answer_it_offers(record)?)));
        if let Some((record, answers)) = &answering {
            actions.push(action(
                &send_as_answer_title(&answers.title),
                "lackey.sendAsAnswer",
                json!([record.region.id, answers.question]),
            ));
        }
        let offering = regions
            .iter()
            .filter(|(record, _)| record.offers_a_task())
            .filter(|(record, _)| self.answer_it_offers(record).is_none())
            .max_by_key(|(_, extra_lines)| *extra_lines);
        if let Some((record, _)) = offering
            && self.running_task().is_none()
        {
            actions.extend(self.offer_actions(record));
        }
        let answered = regions.iter().find_map(|(record, _)| {
            let reply = record.reply.as_ref()?;
            (reply.verdict != ReplyVerdict::Failed).then_some((record, reply))
        });
        if let Some((record, reply)) = answered {
            let id = json!([record.region.id]);
            if !reply.citations.is_empty() {
                actions.push(action("lackey: Show code", "lackey.showCode", id.clone()));
            }
            if reply.verdict == ReplyVerdict::Answered {
                let place = reply.placed.as_ref().map(|placed| &placed.place);
                actions.extend(placement_actions(place, &id));
            }
        }
        let acting: Vec<&str> = regions
            .iter()
            .filter(|(record, _)| record.acting_kind().is_some())
            .map(|(record, _)| record.region.id.as_str())
            .collect();
        if !acting.is_empty() {
            actions.push(action("lackey: Dismiss", "lackey.dismiss", json!(acting)));
        }
        let all: Vec<&str> = regions
            .iter()
            .map(|(record, _)| record.region.id.as_str())
            .collect();
        if !all.is_empty() {
            actions.extend(label_actions(&all));
        }
        actions
    }

    /// What an instruction offers: *do this*; when Jev says it carries the finished task of
    /// its file on, *do this · continues "…"* first and *do this as a new task* beside it (R12);
    /// when Jev could not be asked, only *do this as a new task*, saying continuing needs Jev.
    fn offer_actions(&self, record: &RegionRecord) -> Vec<CodeActionOrCommand> {
        let id = &record.region.id;
        let subject = offer_subject(record);
        let price = self.offer_price();
        let as_new = |needs_jev| {
            let title = new_task_offer_title(&subject, &price, needs_jev);
            action(&title, "lackey.do", json!([id]))
        };
        match record.triaged.continues.as_ref().map(MayContinue::offer) {
            None | Some(TaskOffer::New) => {
                vec![action(
                    &offer_title(&subject, &price),
                    "lackey.do",
                    json!([id]),
                )]
            }
            Some(TaskOffer::Continues { task, title }) => vec![
                action(
                    &continues_offer_title(&subject, &title),
                    "lackey.continue",
                    json!([id, task]),
                ),
                as_new(ContinuingNeedsJev::No),
            ],
            Some(TaskOffer::NewSinceContinuingNeedsJev) => vec![as_new(ContinuingNeedsJev::Yes)],
        }
    }

    fn ask_actions(&self, path: &Path, first: u32, last: u32) -> Vec<CodeActionOrCommand> {
        lock(&self.asks)
            .iter()
            .filter(|pending| {
                pending.editor_path == path && first <= pending.line && pending.line <= last
            })
            .flat_map(|pending| {
                pending.options.iter().map(|option| {
                    action(
                        &format!("lackey: {option}"),
                        "lackey.answer",
                        json!([pending.id, option]),
                    )
                })
            })
            .collect()
    }

    /// For each question of the agent's on the lines: on its own lines, an action per option
    /// (and its default), the moves of [`placement_actions`] and *Dismiss*; on its lines and the
    /// answer typed under it, *send this answer* once something is typed. Saving never sends
    /// (R14).
    fn question_actions(&self, path: &Path, first: u32, last: u32) -> Vec<CodeActionOrCommand> {
        let on = |span: Span| span.start <= last && first <= span.end;
        let text = self.text_now(path);
        self.open_questions()
            .into_iter()
            .filter(|pending| self.question_file(pending) == path)
            .flat_map(|pending| {
                let id = pending.question.id.clone();
                let Some(lines) = self.question_lines(&pending, &text) else {
                    return Vec::new();
                };
                let typed = self
                    .typed_answer(&pending)
                    .filter(|typed| !typed.text.is_empty());
                let mut actions = Vec::new();
                let on_answer = typed.as_ref().is_some_and(|typed| on(typed.lines));
                if typed.is_some() && (on(lines) || on_answer) {
                    actions.push(action(
                        "lackey: send this answer",
                        "lackey.sendAnswer",
                        json!([id]),
                    ));
                }
                if on(lines) {
                    actions.extend(option_actions(&pending.question, &id));
                    actions.extend(placement_actions(
                        Some(&pending.question.placed),
                        &json!([id]),
                    ));
                    actions.push(action(
                        "lackey: Dismiss",
                        "lackey.dismissQuestion",
                        json!([id]),
                    ));
                }
                actions
            })
            .collect()
    }

    /// For each task's reply marked on the lines: the actions that move it from where it is
    /// ([`placement_actions`]) and *Dismiss what lackey said*, named apart from a region's
    /// *Dismiss* on the same line.
    fn task_reply_actions(&self, path: &Path, first: u32, last: u32) -> Vec<CodeActionOrCommand> {
        self.task_replies_in(path)
            .into_iter()
            .filter(|(_, line)| (first..=last).contains(line))
            .flat_map(|(reply, _)| {
                let id = json!([reply.id]);
                let dismiss = action(
                    "lackey: Dismiss what lackey said",
                    "lackey.dismiss",
                    id.clone(),
                );
                placement_actions(Some(&reply.placed.place), &id)
                    .into_iter()
                    .chain([dismiss])
            })
            .collect()
    }

    /// Runs a command; what the person must hear is said, and an error answers only a malformed
    /// command.
    pub(super) fn execute(self: &Arc<Self>, params: &Value) -> Result<Value, ResponseError> {
        let command = params["command"].as_str().unwrap_or_default();
        let argument = |n: usize| {
            params["arguments"][n]
                .as_str()
                .unwrap_or_default()
                .to_string()
        };
        let (first, second) = (argument(0), argument(1));
        let all_strings: Vec<String> = params["arguments"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|argument| argument.as_str().map(str::to_string))
            .collect();
        let server = Arc::clone(self);
        let on_a_thread = move |work: ServerWork| {
            std::thread::spawn(move || work(&server));
        };
        match command {
            "lackey.do" => on_a_thread(Box::new(move |server| server.do_region(&first))),
            "lackey.continue" => on_a_thread(Box::new(move |server| {
                server.continue_region(&first, &second);
            })),
            "lackey.sendAsAnswer" => on_a_thread(Box::new(move |server| {
                server.send_region_as_answer(&first, &second);
            })),
            "lackey.openAnswer" => self.open_answer(&first),
            "lackey.stop" => self.stop_task(&first),
            "lackey.showDiff" => self.show_diff(&first, Path::new(&second)),
            "lackey.undo" => self.undo_task(&first),
            "lackey.keep" => self.keep_task(&first),
            "lackey.journal" => self.show_journal(&first),
            "lackey.answer" => self.answered(&first, &second),
            "lackey.showCode" => self.show_code(&first),
            "lackey.putInline" => on_a_thread(Box::new(move |server| {
                server.overrule(&first, Placement::Inline);
            })),
            "lackey.moveToNote" => on_a_thread(Box::new(move |server| {
                server.overrule(&first, Placement::NewBuffer);
            })),
            "lackey.dismiss" => on_a_thread(Box::new(move |server| {
                all_strings.iter().for_each(|id| server.dismiss(id));
            })),
            "lackey.taskState" => return Ok(self.task_state()),
            "lackey.answerQuestion" => on_a_thread(Box::new(move |server| {
                server.answer_question(&first, &second);
            })),
            "lackey.sendAnswer" => on_a_thread(Box::new(move |server| {
                server.send_typed_answer(&first);
            })),
            "lackey.goToQuestion" => on_a_thread(Box::new(|server| server.go_to_question())),
            "lackey.dismissQuestion" => on_a_thread(Box::new(move |server| {
                server.dismiss_question(&first);
            })),
            "lackey.label" => {
                // the word, then the regions it labels
                let kind = Kind::of_word(&first);
                let ids = all_strings.into_iter().skip(1).collect::<Vec<_>>();
                on_a_thread(Box::new(move |server| server.label(&ids, kind)));
            }
            other => {
                return Err(ResponseError {
                    code: lsp_server::ErrorCode::InvalidParams as i32,
                    message: format!("unknown command {other}"),
                    data: None,
                });
            }
        }
        Ok(Value::Null)
    }
}

impl Server {
    /// *Put inline* or *Move to a note*, on a question of the agent's or on any other reply.
    fn overrule(self: &Arc<Self>, id: &str, to: Placement) {
        if self
            .open_questions()
            .iter()
            .any(|pending| pending.question.id == id)
        {
            self.overrule_question(id, to);
        } else {
            self.overrule_placement(id, to);
        }
    }
}

/// Whether an action runs the command named.
fn runs(action: &CodeActionOrCommand, command: &str) -> bool {
    match action {
        CodeActionOrCommand::Command(run) => run.command == command,
        CodeActionOrCommand::CodeAction(action) => action
            .command
            .as_ref()
            .is_some_and(|run| run.command == command),
    }
}

/// A question's options as actions, `lackey: answer "keep the table"`, and its default as
/// `lackey: answer with its default (keep the table)`.
fn option_actions(question: &OpenQuestion, id: &str) -> Vec<CodeActionOrCommand> {
    let answer =
        |title: String, option: &str| action(&title, "lackey.answerQuestion", json!([id, option]));
    question
        .options
        .iter()
        .map(|option| answer(format!("lackey: answer \"{option}\""), option))
        .chain(question.default.iter().map(|default| {
            answer(
                format!("lackey: answer with its default ({default})"),
                default,
            )
        }))
        .collect()
}

/// Work a command does off the main loop.
type ServerWork = Box<dyn FnOnce(&Arc<Server>) + Send>;

fn task_actions(task: &str, path: &Path) -> Vec<CodeActionOrCommand> {
    let file = path.to_string_lossy().into_owned();
    vec![
        action("lackey: Show diff", "lackey.showDiff", json!([task, file])),
        action("lackey: Undo this task", "lackey.undo", json!([task])),
        action("lackey: Show journal", "lackey.journal", json!([task])),
    ]
}

/// What moves an answer from where it is: a note's answer opens or goes inline, an inline
/// one goes to a note, and one that waits on its mark (no Jev) goes either way.
fn placement_actions(place: Option<&ReplyPlace>, id: &Value) -> Vec<CodeActionOrCommand> {
    let open = || action("lackey: Open the answer", "lackey.openAnswer", id.clone());
    let inline = || action("lackey: Put inline", "lackey.putInline", id.clone());
    let to_note = || action("lackey: Move to a note", "lackey.moveToNote", id.clone());
    match place {
        Some(ReplyPlace::Note { .. }) => vec![open(), inline()],
        Some(ReplyPlace::Inline { .. }) => vec![to_note()],
        Some(ReplyPlace::WaitsOnItsMark) | None => vec![inline(), to_note()],
    }
}

/// The four labels of the regions on a line: what the person says they were.
fn label_actions(ids: &[&str]) -> Vec<CodeActionOrCommand> {
    [
        ("a question", "question"),
        ("a claim", "claim"),
        ("an instruction", "instruction"),
        ("nothing", "nothing"),
    ]
    .iter()
    .map(|(said, word)| {
        action(
            &format!("lackey: this was {said}"),
            "lackey.label",
            json!(
                std::iter::once(*word)
                    .chain(ids.iter().copied())
                    .collect::<Vec<_>>()
            ),
        )
    })
    .collect()
}

fn action(title: &str, command: &str, arguments: Value) -> CodeActionOrCommand {
    let arguments = arguments.as_array().cloned();
    CodeActionOrCommand::CodeAction(CodeAction {
        title: title.to_string(),
        kind: Some(CodeActionKind::QUICKFIX),
        command: Some(Command {
            title: title.to_string(),
            command: command.to_string(),
            arguments,
        }),
        ..CodeAction::default()
    })
}
