//! A file's marks, published as one list of diagnostics (source `lackey`): the regions'
//! (an answer, a verdict, an offer), the finished tasks' (`✦` on each changed file), what the
//! agent said with `mark`, and the questions waiting on a line.

use std::path::Path;

use lsp_types::{
    Diagnostic, DiagnosticRelatedInformation, DiagnosticSeverity, Location, NumberOrString,
    Position, Range,
};
use serde_json::json;
use sorcerer_lsp::uri_of;

use crate::domain::continuing::{MayContinue, TaskOffer};
use crate::domain::log_text::{reads_as_answer_text, seconds_text, task_mark_text, usd};
use crate::domain::mediums::MarkSeverity;
use crate::domain::placement::ReplyPlace;
use crate::domain::region_record::{RegionRecord, Reply, ReplyVerdict};
use crate::domain::task::OpenQuestion;
use crate::domain::triage::Kind;

use super::asks::Question;
use super::server_state::{Server, lock};

/// The diagnostics' source.
pub(super) const SOURCE: &str = "lackey";

impl Server {
    /// Publishes every mark of a file.
    pub(super) fn publish(&self, path: &Path) {
        let text = self.text_now(path);
        let line_range = |start: u32, end: u32| lines_of(&text, start, end);
        let found = self.records_found(path);
        let mut diagnostics: Vec<Diagnostic> = found
            .iter()
            .enumerate()
            .filter(|(index, _)| !inside_another_offer(&found, *index))
            .filter_map(|(_, (record, start, end))| {
                self.region_mark(record, line_range(*start, *end))
            })
            .collect();
        diagnostics.extend(self.task_marks(path, &line_range));
        diagnostics.extend(self.said_marks(path, &line_range));
        diagnostics.extend(self.ask_marks(path, &line_range));
        diagnostics.extend(self.question_marks(path, &text, &line_range));
        diagnostics.extend(self.task_reply_marks(path, &line_range));
        self.client.publish(path, diagnostics);
    }

    fn region_mark(&self, record: &RegionRecord, range: Range) -> Option<Diagnostic> {
        if let Some(answers) = self.answer_it_offers(record) {
            let message = reads_as_answer_text(&answers.title);
            return Some(self.region_diagnostic(record, range, message, DiagnosticSeverity::HINT));
        }
        if record.was_taken_for_an_answer() {
            // its question is closed: the text was the person's answer, so it carries no offer
            // and no "answered on save"
            return None;
        }
        let kind = record.acting_kind()?;
        let (message, severity) = match (&record.reply, kind) {
            (Some(reply), _) if reply.verdict == ReplyVerdict::Failed => {
                (failed_text(&reply.text), DiagnosticSeverity::WARNING)
            }
            (Some(reply), _) => self.reply_mark(reply),
            (None, Kind::Instruction) => (self.offer_mark(record), DiagnosticSeverity::HINT),
            (None, Kind::Question) if !self.answer_is_running(record) => {
                (question_at_save_text(), DiagnosticSeverity::HINT)
            }
            (None, Kind::Claim) if !self.answer_is_running(record) => {
                (claim_at_save_text(), DiagnosticSeverity::HINT)
            }
            (None, _) => return None,
        };
        Some(self.region_diagnostic(record, range, message, severity))
    }

    /// The offer's mark: `lackey: I can do this · ~$0.50 · sonnet`, or for an instruction that
    /// carries a finished task on, `… · continues "…"`, or, when Jev could not say whether it
    /// does, `… · continuing needs Jev`.
    fn offer_mark(&self, record: &RegionRecord) -> String {
        let price = self.offer_price();
        match record.triaged.continues.as_ref().map(MayContinue::offer) {
            None | Some(TaskOffer::New) => format!("lackey: I can do this · {price}"),
            Some(TaskOffer::Continues { title, .. }) => {
                format!("lackey: I can do this · continues \u{201c}{title}\u{201d}")
            }
            Some(TaskOffer::NewSinceContinuingNeedsJev) => {
                format!("lackey: I can do this · {price} · continuing needs Jev")
            }
        }
    }

    /// A region's mark with this message, its citations related when the editor shows them.
    fn region_diagnostic(
        &self,
        record: &RegionRecord,
        range: Range,
        message: String,
        severity: DiagnosticSeverity,
    ) -> Diagnostic {
        let related = record.reply.as_ref().map(|reply| {
            reply
                .citations
                .iter()
                .map(|(file, line)| DiagnosticRelatedInformation {
                    location: Location {
                        uri: uri_of(&self.root.join(file)),
                        range: Range {
                            start: Position::new(line.saturating_sub(1), 0),
                            end: Position::new(line.saturating_sub(1), 0),
                        },
                    },
                    message: format!("{file}:{line}"),
                })
                .collect::<Vec<_>>()
        });
        Diagnostic {
            range,
            severity: Some(severity),
            code: Some(NumberOrString::String("region".into())),
            source: Some(SOURCE.into()),
            message: self.with_citations(message, record),
            related_information: related
                .filter(|related| !related.is_empty() && self.client.related_information()),
            data: Some(json!({ "region": record.region.id })),
            ..Diagnostic::default()
        }
    }

    /// Whether the question or claim is being answered now: its line already says so
    /// (`researching…`), so it does not also say it is answered at save.
    fn answer_is_running(&self, record: &RegionRecord) -> bool {
        lock(&self.working).contains_key(&record.region.id)
    }

    /// An editor that shows no related information gets the citations in the message.
    fn with_citations(&self, message: String, record: &RegionRecord) -> String {
        let citations = record.reply.as_ref().map(|reply| &reply.citations);
        match citations {
            Some(citations) if !citations.is_empty() && !self.client.related_information() => {
                let cited: Vec<String> = citations
                    .iter()
                    .map(|(file, line)| format!("{file}:{line}"))
                    .collect();
                format!("{message}\n{}", cited.join(", "))
            }
            _ => message,
        }
    }

    /// What a replied region's line says, by where its answer is: a faint `answered below`
    /// over an inline answer, the note's name over one in a note, and the answer itself (its
    /// first sentence when long) over one that waits on its mark or is a verdict.
    fn reply_mark(&self, reply: &Reply) -> (String, DiagnosticSeverity) {
        let spent = spent_text(reply.cost_usd, reply.seconds);
        match reply.placed.as_ref().map(|placed| &placed.place) {
            Some(ReplyPlace::Inline { .. }) => {
                (answered_below_text(&spent), DiagnosticSeverity::HINT)
            }
            Some(ReplyPlace::Note { path }) => (
                answered_in_text(path, &self.open_answer_hint(), &spent),
                DiagnosticSeverity::INFORMATION,
            ),
            Some(ReplyPlace::WaitsOnItsMark) | None => (
                reply_text(reply.verdict, &reply.text, reply.long, &spent),
                DiagnosticSeverity::INFORMATION,
            ),
        }
    }

    /// How the person opens an answer's note: the editor's key when it named one
    /// (`<leader>mlo opens it`), else the action's title.
    fn open_answer_hint(&self) -> String {
        match self.client.key_for("openAnswer") {
            Some(key) => format!("{key} opens it"),
            None => "\u{201c}lackey: Open the answer\u{201d} opens it".into(),
        }
    }

    /// The offer's price part: `~$0.50 · sonnet`.
    pub(super) fn offer_price(&self) -> String {
        self.offer_title()
            .strip_prefix("lackey: do this · ")
            .unwrap_or_default()
            .to_string()
    }

    /// The `✦` marks of the finished tasks on a file. The file the task was asked in counts the
    /// files (`· 2 files ·`); any other file says `· asked in another file ·`, whatever order they were written in.
    fn task_marks(&self, path: &Path, line_range: &dyn Fn(u32, u32) -> Range) -> Vec<Diagnostic> {
        lock(&self.shown)
            .iter()
            .flat_map(|shown| {
                shown
                    .files
                    .iter()
                    .filter(|file| !file.settled && file.editor_path == path)
                    .map(move |file| Diagnostic {
                        range: line_range(file.first_changed_line, file.first_changed_line),
                        severity: Some(DiagnosticSeverity::INFORMATION),
                        code: Some(NumberOrString::String("task".into())),
                        source: Some(SOURCE.into()),
                        message: task_mark_text(&shown.record, file.relative == shown.record.file),
                        data: Some(json!({ "task": shown.record.id })),
                        ..Diagnostic::default()
                    })
            })
            .collect()
    }

    fn said_marks(&self, path: &Path, line_range: &dyn Fn(u32, u32) -> Range) -> Vec<Diagnostic> {
        lock(&self.said)
            .get(path)
            .into_iter()
            .flatten()
            .map(|said| Diagnostic {
                range: line_range(said.line, said.line),
                severity: Some(match said.severity {
                    MarkSeverity::Information => DiagnosticSeverity::INFORMATION,
                    MarkSeverity::Warning => DiagnosticSeverity::WARNING,
                    MarkSeverity::Hint => DiagnosticSeverity::HINT,
                }),
                code: Some(NumberOrString::String("said".into())),
                source: Some(SOURCE.into()),
                message: format!("lackey: {}", said.text),
                data: Some(json!({ "task": said.task })),
                ..Diagnostic::default()
            })
            .collect()
    }

    fn ask_marks(&self, path: &Path, line_range: &dyn Fn(u32, u32) -> Range) -> Vec<Diagnostic> {
        lock(&self.asks)
            .iter()
            .filter(|pending| pending.editor_path == path)
            .map(|pending| Diagnostic {
                range: line_range(pending.line, pending.line),
                severity: Some(DiagnosticSeverity::INFORMATION),
                code: Some(NumberOrString::String("ask".into())),
                source: Some(SOURCE.into()),
                message: Question::of(&pending.question).mark_text(),
                data: Some(json!({ "ask": pending.id })),
                ..Diagnostic::default()
            })
            .collect()
    }
}

impl Server {
    /// The marks of the agent's questions in a file: the wait mark on each question's lines
    /// (in the warning colour), and the send hint on the answer typed under it.
    fn question_marks(
        &self,
        path: &Path,
        text: &str,
        line_range: &dyn Fn(u32, u32) -> Range,
    ) -> Vec<Diagnostic> {
        self.open_questions()
            .into_iter()
            .filter(|pending| self.question_file(pending) == path)
            .flat_map(|pending| {
                let Some(lines) = self.question_lines(&pending, text) else {
                    return Vec::new();
                };
                let mark = |range: Range, message: String, severity, code: &str| Diagnostic {
                    range,
                    severity: Some(severity),
                    code: Some(NumberOrString::String(code.into())),
                    source: Some(SOURCE.into()),
                    message,
                    data: Some(json!({ "question": pending.question.id })),
                    ..Diagnostic::default()
                };
                let waits = mark(
                    line_range(lines.start, lines.end),
                    waits_text(&pending.question),
                    DiagnosticSeverity::WARNING,
                    "question",
                );
                let typed = self
                    .typed_answer(&pending)
                    .filter(|typed| !typed.text.is_empty())
                    .map(|typed| {
                        mark(
                            line_range(typed.lines.start, typed.lines.end),
                            format!("lackey: your answer · {} sends it", self.send_key()),
                            DiagnosticSeverity::HINT,
                            "answer",
                        )
                    });
                std::iter::once(waits).chain(typed).collect()
            })
            .collect()
    }

    /// The key that sends an answer, or the action's name.
    fn send_key(&self) -> String {
        self.client
            .key_for("sendAnswer")
            .unwrap_or_else(|| "lackey: send this answer".into())
    }
}

/// What a question's mark says: that lackey waits, and how to answer. A question that waits on
/// its mark (no Jev placed it) says the question itself, since it is nowhere else.
///
/// Example: `lackey waits for your answer: type it below, or pick one`.
fn waits_text(question: &OpenQuestion) -> String {
    let how = match question.options.is_empty() {
        true => "type it below",
        false => "type it below, or pick one",
    };
    match question.placed {
        ReplyPlace::WaitsOnItsMark => format!(
            "{}\nlackey waits for your answer: put it inline or in a note to answer there",
            Question::of(&question.text).mark_text()
        ),
        _ => format!("lackey waits for your answer: {how}"),
    }
}

impl Server {
    /// The marks of a task's replies, each on its instruction's line: where the reply is, or
    /// its first sentence when it waits there (no Jev).
    fn task_reply_marks(
        &self,
        path: &Path,
        line_range: &dyn Fn(u32, u32) -> Range,
    ) -> Vec<Diagnostic> {
        self.task_replies_in(path)
            .into_iter()
            .map(|(reply, line)| {
                let (message, severity) = self.task_reply_mark(&reply.placed.place, &reply.text);
                Diagnostic {
                    range: line_range(line, line),
                    severity: Some(severity),
                    code: Some(NumberOrString::String("reply".into())),
                    source: Some(SOURCE.into()),
                    message,
                    data: Some(json!({ "reply": reply.id })),
                    ..Diagnostic::default()
                }
            })
            .collect()
    }

    /// What the instruction's line says of a task's reply, by where it is: a faint `lackey:
    /// said below`, the note's name, or the reply's first sentence when it waits.
    fn task_reply_mark(&self, place: &ReplyPlace, text: &str) -> (String, DiagnosticSeverity) {
        match place {
            ReplyPlace::Inline { .. } => ("lackey: said below".into(), DiagnosticSeverity::HINT),
            ReplyPlace::Note { path } => (
                said_in_text(path, &self.open_answer_hint()),
                DiagnosticSeverity::INFORMATION,
            ),
            ReplyPlace::WaitsOnItsMark => (said_more_text(text), DiagnosticSeverity::INFORMATION),
        }
    }
}

/// The mark over a task's reply in the task's note: `lackey: said in
/// t3-rename-order-to-purchase.md · <leader>mlo opens it`.
fn said_in_text(path: &str, open: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    format!("lackey: said in {name} \u{b7} {open}")
}

/// What a task's reply that waits on its line says: its first sentence, and how to see it all.
///
/// Example: `lackey said more: Renamed 16 files. · “lackey: Move to a note” shows it`.
fn said_more_text(text: &str) -> String {
    format!(
        "lackey said more: {} \u{b7} \u{201c}lackey: Move to a note\u{201d} shows it",
        first_sentence(text)
    )
}

/// What a replied region that waits on its mark says: `lackey: holds`, `lackey: does not
/// hold: <why>`, `lackey: cannot tell: <why>`, or the answer (only its first sentence and how
/// to see the rest when it is long), then its cost and time.
///
/// Example: a long answer reads `lackey: Tax is added at checkout. · “lackey: Move to a note”
/// shows the whole answer` and below it `$0.09 · 15s`.
fn reply_text(verdict: ReplyVerdict, text: &str, long: bool, spent: &str) -> String {
    let said = match (verdict, long) {
        (ReplyVerdict::Holds, _) => "holds".to_string(),
        (ReplyVerdict::DoesNotHold, _) => format!("does not hold: {}", text.trim()),
        (ReplyVerdict::CannotTell, _) => format!("cannot tell: {}", text.trim()),
        (ReplyVerdict::Answered, true) => format!(
            "{} \u{b7} \u{201c}lackey: Move to a note\u{201d} shows the whole answer",
            first_sentence(text)
        ),
        (ReplyVerdict::Answered, false) | (ReplyVerdict::Failed, _) => text.trim().to_string(),
    };
    format!("lackey: {said}\n{spent}")
}

/// The faint mark over an answer written under its question: `lackey: answered below`.
fn answered_below_text(spent: &str) -> String {
    format!("lackey: answered below\n{spent}")
}

/// The mark over an answer placed in a note: `lackey: answered in
/// 2026-12-03-where-is-total-called.md · <leader>mlo opens it`.
fn answered_in_text(path: &str, open: &str, spent: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    format!("lackey: answered in {name} \u{b7} {open}\n{spent}")
}

/// What a reply cost and how long it took: `$0.02 · 3s`.
fn spent_text(cost: f64, seconds: f64) -> String {
    format!("{} \u{b7} {}", usd(cost), seconds_text(seconds))
}

/// What a failed answer or check says: why, and that saving asks again.
///
/// Example: `lackey: could not answer: claude: Reached maximum budget ($0.25)
/// (error_max_budget_usd) · save to ask again`.
fn failed_text(why: &str) -> String {
    let why = match why.trim() {
        "" => "the call failed and said no more",
        why => why,
    };
    format!("lackey: could not answer: {why} \u{b7} save to ask again")
}

fn first_sentence(text: &str) -> String {
    text.split_inclusive(". ")
        .next()
        .unwrap_or(text)
        .trim()
        .to_string()
}

/// Whole lines `start..=end` (from 1) of the text, ending at the end of the last one (in
/// UTF-16 units, the protocol's default); a line past the end is the last line.
pub(super) fn lines_of(text: &str, start: u32, end: u32) -> Range {
    let lines: Vec<&str> = text.lines().collect();
    let last = lines.len().max(1) as u32;
    let (start, end) = (start.clamp(1, last), end.clamp(1, last));
    let length = lines
        .get(end as usize - 1)
        .map_or(0, |line| line.encode_utf16().count() as u32);
    Range {
        start: Position::new(start - 1, 0),
        end: Position::new(end - 1, length),
    }
}
/// Whether a region's offer sits inside another region's offer (a comment inside a stub): its
/// mark would say "I can do this" twice for one thing, so only the larger one is drawn.
fn inside_another_offer(found: &[(RegionRecord, u32, u32)], index: usize) -> bool {
    let (record, start, end) = &found[index];
    record.offers_a_task()
        && found
            .iter()
            .enumerate()
            .any(|(other, (outer, outer_start, outer_end))| {
                let holds = outer_start <= start && end <= outer_end;
                let larger = outer_end - outer_start > end - start || other < index;
                other != index && outer.offers_a_task() && holds && larger
            })
}

/// What an unanswered question says: `lackey: a question · I answer it when you save`.
fn question_at_save_text() -> String {
    "lackey: a question \u{b7} I answer it when you save".into()
}

/// What an unchecked claim says: `lackey: I check this when you save`.
fn claim_at_save_text() -> String {
    "lackey: I check this when you save".into()
}
