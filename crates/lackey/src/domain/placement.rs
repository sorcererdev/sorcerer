//! Placement: where one of lackey's replies goes, asked of Jev. A reply is an answer to a
//! question saved in a file, a task's report, or a question a task asks. Jev chooses between
//! `inline` (text written under what was asked, in that file) and `buffer` (a note of its own,
//! opened beside the code), seeing what was asked, the reply, its shape counted by code, its
//! kind, where it was asked and its whole file. Code decides from the distribution: inline
//! when Jev gives it at least 0.5. Two guards are about what is possible, not about intent: a
//! reply that cannot be written as a comment in its file is never inline, and an empty reply is
//! nothing (it is never asked about).

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use sorcerer_core::domain::language::CommentMarks;
use sorcerer_models::domain::decide::{Answer, Confidence, Question, Shape, UnsureAnswer, Weighed};

use crate::domain::answer_prompt::read_answer;
use crate::domain::log_text::usd;

/// How likely Jev must find it that a reply belongs inline for lackey to write it there. Set
/// at the middle until the placement corpus (`corpus/lackey/placement`) is recorded.
pub const INLINE_CUT: f64 = 0.5;
/// Jev's placement calls are recorded in the ledger with this verb, and counted under the
/// triage cap.
pub const PLACE_VERB: &str = "place";

/// What a reply answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReplyKind {
    /// The answer to a question the person saved.
    Answer,
    /// What a task tells the person: a note, or its last words.
    Report,
    /// A question a task asks the person.
    Question,
}

impl ReplyKind {
    pub fn word(self) -> &'static str {
        match self {
            ReplyKind::Answer => "answer",
            ReplyKind::Report => "report",
            ReplyKind::Question => "question",
        }
    }
}

/// Where the person asked, as Jev is told it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskedIn {
    CodeComment,
    /// Text inside code that is not a comment line of its own, such as a docstring.
    Docstring,
    Prose,
    /// A file under `.sorcerer/notes/`.
    Note,
    /// A paragraph alone under its heading.
    EmptySection,
}

impl AskedIn {
    fn text(self) -> &'static str {
        match self {
            AskedIn::CodeComment => "a comment in code",
            AskedIn::Docstring => "a docstring",
            AskedIn::Prose => "prose",
            AskedIn::Note => "a note",
            AskedIn::EmptySection => "an empty section",
        }
    }
}

/// A question's options, as the agent gave them: none for an open question.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QuestionOptions {
    pub options: Vec<String>,
    pub default: Option<String>,
}

/// One reply to place, with what Jev reads about it.
#[derive(Debug, Clone, PartialEq)]
pub struct ReplyToPlace {
    /// What the person wrote: the question, or the task's instruction.
    pub asked: String,
    pub reply: String,
    pub kind: ReplyKind,
    /// For a question, its options; `None` for an answer or a report.
    pub options: Option<QuestionOptions>,
    pub asked_in: AskedIn,
    /// The whole file it was asked in, where it was asked marked (`triage_context::around_text`).
    pub around: String,
}

/// What code counts in a reply, so Jev need not: its lines and sentences, whether it has a
/// heading, a list, a table or a fenced block, and how many `path:line` citations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReplyShape {
    pub lines: usize,
    pub sentences: usize,
    pub heading: bool,
    pub list: bool,
    pub table: bool,
    pub fenced_block: bool,
    pub citations: usize,
}

impl ReplyShape {
    /// The shape of a reply's text.
    ///
    /// Example: `Two steps:\n- read it\n- write it\n` has 3 lines, 1 sentence and a list.
    pub fn of(reply: &str) -> ReplyShape {
        let lines: Vec<&str> = reply
            .lines()
            .filter(|line| !line.trim().is_empty())
            .collect();
        let starts = |line: &&str, marks: &[&str]| {
            let line = line.trim_start();
            marks.iter().any(|mark| line.starts_with(mark))
        };
        ReplyShape {
            lines: lines.len(),
            sentences: sentences_in(reply),
            heading: lines.iter().any(|line| starts(line, &["#"])),
            list: lines.iter().any(|line| is_list_item(line)),
            table: lines.iter().filter(|line| starts(line, &["|"])).count() >= 2,
            fenced_block: lines.iter().any(|line| starts(line, &["```", "~~~"])),
            citations: read_answer(reply).2.len(),
        }
    }

    /// The shape in words: `3 lines, 1 sentence, a list, 2 path:line citations`.
    fn text(&self) -> String {
        let plural = |n: usize, one: &str| match n {
            1 => format!("1 {one}"),
            n => format!("{n} {one}s"),
        };
        let has = [
            (self.heading, "a heading"),
            (self.list, "a list"),
            (self.table, "a table"),
            (self.fenced_block, "a fenced block"),
        ];
        [
            plural(self.lines, "line"),
            plural(self.sentences, "sentence"),
        ]
        .into_iter()
        .chain(
            has.iter()
                .filter(|(yes, _)| *yes)
                .map(|(_, said)| said.to_string()),
        )
        .chain((self.citations > 0).then(|| plural(self.citations, "path:line citation")))
        .collect::<Vec<_>>()
        .join(", ")
    }
}

/// The sentences: each `.`, `?` or `!` that ends a word (a space or the end follows it), so a
/// path such as `src/a.txt` ends none; a text with words and no such mark is one.
fn sentences_in(reply: &str) -> usize {
    let chars: Vec<char> = reply.chars().collect();
    let ends = chars
        .windows(2)
        .filter(|pair| ".?!".contains(pair[0]) && pair[1].is_whitespace())
        .count()
        + usize::from(chars.last().is_some_and(|last| ".?!".contains(*last)));
    ends.max(usize::from(!reply.trim().is_empty()))
}

fn is_list_item(line: &str) -> bool {
    let line = line.trim_start();
    let numbered = line.split_once(". ").is_some_and(|(number, _)| {
        !number.is_empty() && number.chars().all(|c| c.is_ascii_digit())
    });
    line.starts_with("- ") || line.starts_with("* ") || numbered
}

/// The one question about a reply: inline or a buffer of its own. For a question of a task's,
/// it also names its options and how long a discussion is likely (R1). The reply goes whole,
/// however long: its length is what most often decides, and nothing of it is cut.
pub fn placement_question(reply: &ReplyToPlace) -> Question {
    Question {
        kind: "placement".into(),
        instructions: "Lackey has a reply to what the person wrote. Where should the reply go?"
            .into(),
        shape: Shape::Choice(vec![
            (
                "inline".into(),
                "short and belongs where it was asked: a fact, a yes or no, one to three \
                 sentences, a question with a quick answer"
                    .into(),
            ),
            (
                "buffer".into(),
                "a document of its own: steps, a list, a table, code, a report, several \
                 paragraphs, or a question that needs explaining or back and forth"
                    .into(),
            ),
        ]),
        context: context_of(reply),
        unsure: UnsureAnswer::NotAllowed,
    }
}

fn context_of(reply: &ReplyToPlace) -> Vec<(String, String)> {
    let named = |name: &str, text: String| (name.to_string(), text);
    let mut context = vec![
        named("asked", reply.asked.clone()),
        named("reply", reply.reply.clone()),
        named("reply_shape", ReplyShape::of(&reply.reply).text()),
        named("reply_kind", reply.kind.word().into()),
    ];
    if let Some(options) = &reply.options {
        context.push(named("options", options_text(options)));
        context.push(named("discussion", discussion_text()));
    }
    context.push(named("asked_in", reply.asked_in.text().into()));
    context.push(named("around", reply.around.clone()));
    context
}

/// A question's options for Jev: `2 options (keep the table, rename it), the default: keep the
/// table`, or `none: the person answers in their own words`.
fn options_text(options: &QuestionOptions) -> String {
    if options.options.is_empty() {
        return "none: the person answers in their own words".into();
    }
    let listed = format!(
        "{} options ({})",
        options.options.len(),
        options.options.join(", ")
    );
    match &options.default {
        Some(default) => format!("{listed}, the default: {default}"),
        None => listed,
    }
}

fn discussion_text() -> String {
    "how long a discussion is likely: a quick one-line answer goes inline; an open question \
     that needs explaining or back and forth goes to the note"
        .into()
}

/// Where Jev's answer puts a reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Placement {
    /// Written under what was asked, in that file.
    Inline,
    /// A note of its own, opened beside the code.
    NewBuffer,
}

/// Whether a reply can be written inline at all: as a comment in its file, by an editor that
/// applies edits, under a question whose text is still there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineFit {
    Fits,
    DoesNotFit,
}

/// Whether the reply can be written as a comment with these marks: not when the file's
/// comments close and the reply holds the closing mark, since it would end the comment early.
///
/// Example: with `<!--` and `-->`, a reply quoting `-->` does not fit; any reply fits with `#`.
pub fn comment_fit(reply: &str, marks: Option<&CommentMarks>) -> InlineFit {
    match marks.and_then(|marks| marks.end.as_deref()) {
        Some(end) if reply.contains(end) => InlineFit::DoesNotFit,
        _ => InlineFit::Fits,
    }
}

/// How likely Jev finds it that the reply belongs inline: from the choice's distribution, else
/// from its confidence; `None` when Jev did not answer.
pub fn inline_likelihood(weighed: &Weighed) -> Option<f64> {
    if let Some((_, p)) = weighed
        .distribution
        .iter()
        .find(|(word, _)| word == "inline")
    {
        return Some(*p);
    }
    match &weighed.answer {
        Answer::Chosen(word, Confidence::Known(p)) if word == "inline" => Some(*p),
        Answer::Chosen(word, Confidence::Known(p)) if word == "buffer" => Some(1.0 - p),
        _ => None,
    }
}

/// Where the reply goes: inline when Jev gives `inline` at least 0.5 and the reply fits, else
/// a buffer; `None` when Jev did not answer, and then nothing is placed.
///
/// Example: inline 0.7 is inline; inline 0.7 for a reply that does not fit is a buffer; inline
/// 0.3 is a buffer.
pub fn placement_of(weighed: &Weighed, fit: InlineFit) -> Option<Placement> {
    let inline = inline_likelihood(weighed)?;
    Some(match fit {
        InlineFit::Fits if inline >= INLINE_CUT => Placement::Inline,
        _ => Placement::NewBuffer,
    })
}

/// Where a reply is now, so its marks and the overrule actions know where its text is.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "at", rename_all = "kebab-case")]
pub enum ReplyPlace {
    /// Written under what was asked; `written` is the text as it went in, comment marks and
    /// origin line included, so it can be found and taken out again.
    Inline { written: String },
    /// In a note, relative to the root with `/`.
    Note { path: String },
    /// Not placed (Jev could not be asked): it waits on a mark on the asking line.
    #[default]
    WaitsOnItsMark,
}

/// A reply placed: where, and how likely Jev found inline (for the labels).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Placed {
    pub place: ReplyPlace,
    pub jev_inline: Option<f64>,
}

/// How the person reads a question lackey asks, where it is placed: `lackey asks: ` and the
/// question. The answer is what they write under it (inline) or after it (in a note).
///
/// Example: `Rename the orders table too?` is `lackey asks: Rename the orders table too?`.
pub fn question_reply_text(question: &str) -> String {
    format!("{QUESTION_START}{}", question.trim())
}

/// What a placed question starts with.
pub const QUESTION_START: &str = "lackey asks: ";

/// The quiet line under a placed reply: who wrote it, what it cost and when.
///
/// Example: `— lackey · sonnet · $0.01 · 2026-12-03`; a task's reply, with no cost of its own,
/// is `— lackey · task t3 · 2026-12-03`.
pub fn origin_line_text(by: &str, cost_usd: Option<f64>, day: NaiveDate) -> String {
    match cost_usd {
        Some(cost) => format!(
            "\u{2014} lackey \u{b7} {by} \u{b7} {} \u{b7} {day}",
            usd(cost)
        ),
        None => format!("\u{2014} lackey \u{b7} {by} \u{b7} {day}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weighed(inline: f64) -> Weighed {
        Weighed {
            answer: Answer::Chosen("inline".into(), Confidence::Known(inline)),
            distribution: vec![("inline".into(), inline), ("buffer".into(), 1.0 - inline)],
        }
    }

    fn reply(kind: ReplyKind, options: Option<QuestionOptions>) -> ReplyToPlace {
        ReplyToPlace {
            asked: "Rename the orders table too?".into(),
            reply: "Rename the orders table too?".into(),
            kind,
            options,
            asked_in: AskedIn::CodeComment,
            around: "> # rename Order to Purchase\n".into(),
        }
    }

    #[test]
    fn a_reply_jev_calls_inline_above_the_cut_is_inline() {
        assert_eq!(
            placement_of(&weighed(0.7), InlineFit::Fits),
            Some(Placement::Inline)
        );
        assert_eq!(
            placement_of(&weighed(0.5), InlineFit::Fits),
            Some(Placement::Inline)
        );
        assert_eq!(
            placement_of(&weighed(0.3), InlineFit::Fits),
            Some(Placement::NewBuffer)
        );
        assert_eq!(placement_of(&Weighed::unsure(), InlineFit::Fits), None);
        let buffer_without_distribution = Weighed {
            answer: Answer::Chosen("buffer".into(), Confidence::Known(0.8)),
            distribution: Vec::new(),
        };
        assert_eq!(
            placement_of(&buffer_without_distribution, InlineFit::Fits),
            Some(Placement::NewBuffer)
        );
    }

    #[test]
    fn a_reply_that_cannot_be_a_comment_is_never_inline() {
        let closing = CommentMarks {
            start: "<!--".into(),
            end: Some("-->".into()),
        };
        let quoting = "It ends at the `-->` mark.";
        assert_eq!(comment_fit(quoting, Some(&closing)), InlineFit::DoesNotFit);
        assert_eq!(
            comment_fit("It ends there.", Some(&closing)),
            InlineFit::Fits
        );
        assert_eq!(
            comment_fit(quoting, Some(&CommentMarks::line("#"))),
            InlineFit::Fits
        );
        assert_eq!(comment_fit(quoting, None), InlineFit::Fits);
        assert_eq!(
            placement_of(&weighed(0.95), InlineFit::DoesNotFit),
            Some(Placement::NewBuffer)
        );
    }

    #[test]
    fn the_reply_shape_counts_lists_and_code() {
        let reply = "Two steps, see src/a.txt:3.\n\n- read it\n- write it\n\n```\nx = 1\n```\n";
        let shape = ReplyShape::of(reply);
        assert_eq!(
            shape,
            ReplyShape {
                lines: 6,
                sentences: 1,
                heading: false,
                list: true,
                table: false,
                fenced_block: true,
                citations: 1,
            }
        );
        assert_eq!(
            shape.text(),
            "6 lines, 1 sentence, a list, a fenced block, 1 path:line citation"
        );
        let table = ReplyShape::of("# Costs\n\n| a | b |\n|---|---|\n1. first. Then more.\n");
        assert!(table.heading && table.table && table.list);
        assert_eq!(ReplyShape::of("Yes.").text(), "1 line, 1 sentence");
    }

    #[test]
    fn a_questions_placement_question_names_its_options_and_the_discussion_line() {
        let options = QuestionOptions {
            options: vec!["keep the table".into(), "rename it".into()],
            default: Some("keep the table".into()),
        };
        let question = placement_question(&reply(ReplyKind::Question, Some(options)));
        let names: Vec<&str> = question
            .context
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(
            names,
            [
                "asked",
                "reply",
                "reply_shape",
                "reply_kind",
                "options",
                "discussion",
                "asked_in",
                "around"
            ]
        );
        let said = |name: &str| {
            question
                .context
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, text)| text.clone())
                .unwrap()
        };
        assert_eq!(
            said("options"),
            "2 options (keep the table, rename it), the default: keep the table"
        );
        assert!(said("discussion").starts_with("how long a discussion is likely"));
        assert_eq!(said("reply_kind"), "question");
        assert_eq!(said("asked_in"), "a comment in code");
        let long = ReplyToPlace {
            reply: "a".repeat(5000),
            ..reply(ReplyKind::Report, None)
        };
        assert_eq!(placement_question(&long).context[1].1.chars().count(), 5000);
        let answer = placement_question(&reply(ReplyKind::Answer, None));
        assert!(answer.context.iter().all(|(name, _)| name != "discussion"));
        let open = options_text(&QuestionOptions::default());
        assert_eq!(open, "none: the person answers in their own words");
    }

    #[test]
    fn the_origin_line_names_who_what_it_cost_and_the_day() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        assert_eq!(
            origin_line_text("sonnet", Some(0.012), day),
            "\u{2014} lackey \u{b7} sonnet \u{b7} $0.01 \u{b7} 2026-12-03"
        );
        assert_eq!(
            origin_line_text("task t3", None, day),
            "\u{2014} lackey \u{b7} task t3 \u{b7} 2026-12-03"
        );
    }
}
