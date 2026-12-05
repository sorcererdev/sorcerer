//! Two more questions triage asks of Jev about a region, beside its kind (design 2.6, R12):
//!
//! - `continues`: an instruction written in the file whose latest task has finished its turn
//!   may carry that task on. Jev says whether it does; when it does, the offer resumes the earlier
//!   task's session (`lackey: do this · continues "…"`), with *as a new task* beside it. Without
//!   Jev nothing decides in its place: only *as a new task* is offered, and the offer says
//!   continuing needs Jev.
//! - `answers_open_question`: while a task waits on its question, text written somewhere other
//!   than under the question may be its answer. Jev says whether it is; when it is, the region
//!   offers `lackey: send this as your answer to "…"`, never sent unasked.
//!
//! What is typed under the question is the answer by the rule of position and is never triaged
//! at all (see `Look::talk`).

use serde::{Deserialize, Serialize};
use sorcerer_models::domain::decide::{Question, Shape, UnsureAnswer, Weighed};

use crate::domain::log_text::title_of;
use crate::domain::region::Region;
use crate::domain::task::{TaskRecord, TaskState};

/// How likely Jev must find it that a new instruction carries an earlier task on, for the offer
/// to resume that task's session.
pub const CONTINUES_CUT: f64 = 0.5;
/// How likely Jev must find it that a region answers the open question, for the region to
/// offer itself as the answer.
pub const ANSWERS_CUT: f64 = 0.5;

/// The task a new instruction in `file` may continue: the latest task asked in that file, and
/// only when its agent finished its turn (`done`, or `kept` once its files were saved) and its
/// session can be resumed. When the latest task failed, was stopped, interrupted or undone, or
/// waits on its question (its answer resumes it), nothing is offered to continue and the
/// instruction runs as a new task: an older finished task is never reached back for, since its
/// session remembers work the person has since thrown away (ruling R4).
///
/// Example: tasks asked in `src/booking` that ended `done` at 10:00 and `kept` at 11:00: the
/// 11:00 one. Had the 11:00 one ended `undone`, none.
pub fn task_to_continue<'a>(tasks: &'a [TaskRecord], file: &str) -> Option<&'a TaskRecord> {
    tasks
        .iter()
        .filter(|task| task.file == file)
        .max_by_key(|task| task.started)
        .filter(|latest| latest.session_id.is_some())
        .filter(|latest| matches!(latest.state, TaskState::Done | TaskState::Kept))
}

/// What Jev said of a new instruction written where a finished task was asked: whether it
/// carries that task on. Kept on the region's record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MayContinue {
    /// The earlier task's id.
    pub task: String,
    /// The earlier task's title, for the offer (`rename Order to Purchase everywhere`).
    pub title: String,
    /// How likely Jev finds it that the instruction continues the task; `None` when Jev could
    /// not be asked (no key, the triage cap spent, the call failed).
    pub jev: Option<f64>,
}

/// What *do this* offers for an instruction.
#[derive(Debug, Clone, PartialEq)]
pub enum TaskOffer {
    /// A new task, as always: no finished task here, or Jev says the instruction is new work.
    New,
    /// Jev says it carries the task on: the offer resumes that task's session, and *as a new
    /// task* stands beside it.
    Continues { task: String, title: String },
    /// A finished task is here, but Jev could not be asked: only *as a new task*, saying that
    /// continuing needs Jev.
    NewSinceContinuingNeedsJev,
}

impl MayContinue {
    /// The earlier task and Jev's word: what the offer is.
    pub fn offer(&self) -> TaskOffer {
        match self.jev {
            Some(p) if p >= CONTINUES_CUT => TaskOffer::Continues {
                task: self.task.clone(),
                title: self.title.clone(),
            },
            Some(_) => TaskOffer::New,
            None => TaskOffer::NewSinceContinuingNeedsJev,
        }
    }

    /// Jev's answer to [`continues_question`], or no answer.
    pub fn of(earlier: &TaskRecord, answer: Option<&Weighed>) -> MayContinue {
        MayContinue {
            task: earlier.id.clone(),
            title: title_of(&earlier.instruction),
            jev: answer.and_then(|weighed| weighed.answer.p_yes()),
        }
    }
}

/// Whether a new instruction carries a finished task on, for Jev: the instruction, and the
/// earlier task's instruction, its last words, the files it changed and where it was asked.
/// Nothing is cut.
pub fn continues_question(region: &Region, earlier: &TaskRecord) -> Question {
    let named = |name: &str, text: String| (name.to_string(), text);
    let mut context = vec![
        named("text", region.text.clone()),
        named("earlier_instruction", earlier.instruction.clone()),
        named(
            "where",
            format!(
                "the new instruction is at line {} of {}; the earlier one was asked at line {}",
                region.lines.start + region.asked_at,
                region.file,
                earlier.line
            ),
        ),
    ];
    context.extend(
        earlier
            .note
            .clone()
            .map(|said| named("earlier_last_words", said)),
    );
    if !earlier.files.is_empty() {
        let files: Vec<&str> = earlier
            .files
            .iter()
            .map(|file| file.path.as_str())
            .collect();
        context.push(named("earlier_files", files.join("\n")));
    }
    Question {
        kind: "continues".into(),
        instructions: "The person's coding assistant finished `earlier_instruction` in this \
                       file. Now the person wrote the instruction `text`. Does `text` carry that \
                       earlier work on (a follow-up, a correction, the next step of it), rather \
                       than asking for something new?"
            .into(),
        shape: Shape::Noul {
            yes: "yes: it carries the earlier work on".into(),
            no: "no: it is new work".into(),
        },
        context,
        unsure: UnsureAnswer::NotAllowed,
    }
}

/// A question a task waits on, as triage sees it: its text and where it stands.
#[derive(Debug, Clone, PartialEq)]
pub struct WaitingQuestion {
    /// The question's id, as the editor's actions name it.
    pub id: String,
    /// The question, in the agent's words.
    pub text: String,
    /// The file its text is in (relative, `/`: the instruction's file, or the task's note) and
    /// its first line, from 1.
    pub file: String,
    pub line: u32,
}

/// What Jev said of a region written while a task waits on its question: whether it answers
/// the question. Kept on the region's record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnswersQuestion {
    /// The question's id.
    pub question: String,
    /// The question's first line, for the offer.
    pub title: String,
    /// How likely Jev finds it that the region answers the question.
    pub jev: f64,
}

impl AnswersQuestion {
    /// Jev's answer to [`answers_question`]; `None` when Jev gave none.
    pub fn of(waiting: &WaitingQuestion, answer: &Weighed) -> Option<AnswersQuestion> {
        Some(AnswersQuestion {
            question: waiting.id.clone(),
            title: question_title(&waiting.text),
            jev: answer.answer.p_yes()?,
        })
    }

    /// Whether Jev found it likely enough that the region is the answer.
    pub fn is_the_answer(&self) -> bool {
        self.jev >= ANSWERS_CUT
    }
}

/// Whether a region answers the question a task waits on, for Jev: the question, the region and
/// how far apart they are. Nothing is cut.
pub fn answers_question(region: &Region, waiting: &WaitingQuestion) -> Question {
    let named = |name: &str, text: String| (name.to_string(), text);
    Question {
        kind: "answers_open_question".into(),
        instructions: "The person's coding assistant asked the person `question` and waits for \
                       the answer. The person wrote `text`, not under the question but \
                       elsewhere. Is `text` the person's answer to `question`?"
            .into(),
        shape: Shape::Noul {
            yes: "yes: it answers the question".into(),
            no: "no: it is about something else".into(),
        },
        context: vec![
            named("question", waiting.text.clone()),
            named("text", region.text.clone()),
            named("apart", apart_text(region, waiting)),
        ],
        unsure: UnsureAnswer::NotAllowed,
    }
}

/// How far apart a region and the question are, in words.
///
/// Example: `text is in src/booking at line 40; the question is in the same file at line 12, 28
/// lines above`.
fn apart_text(region: &Region, waiting: &WaitingQuestion) -> String {
    let here = format!("text is in {} at line {}", region.file, region.lines.start);
    if region.file != waiting.file {
        return format!(
            "{here}; the question is in another file, {} at line {}",
            waiting.file, waiting.line
        );
    }
    let (at, line) = (region.lines.start, waiting.line);
    let how_far = match at.cmp(&line) {
        std::cmp::Ordering::Greater => format!("{} lines above", at - line),
        std::cmp::Ordering::Less => format!("{} lines below", line - at),
        std::cmp::Ordering::Equal => "on the same line".to_string(),
    };
    format!("{here}; the question is in the same file at line {line}, {how_far}")
}

/// A question's first line, for an offer: `Keep the old table name?`.
fn question_title(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .to_string()
}

#[cfg(test)]
mod tests {
    use sorcerer_core::domain::unit::Span;
    use sorcerer_models::domain::decide::{Answer, Confidence};

    use super::*;
    use crate::domain::region::RegionPlace;

    fn task(id: &str, file: &str, state: TaskState, at: &str) -> TaskRecord {
        TaskRecord {
            state,
            session_id: Some("s1".into()),
            ..TaskRecord::started(
                id,
                "Rename Order to Purchase.",
                file,
                3,
                at.parse().unwrap(),
            )
        }
    }

    fn region(file: &str, line: u32) -> Region {
        Region::new(
            file,
            Span {
                start: line,
                end: line,
            },
            "# now the tests too\n",
            RegionPlace::Comment,
            None,
        )
    }

    fn yes(p: f64) -> Weighed {
        Weighed {
            answer: Answer::Yes(Confidence::Known(p)),
            distribution: Vec::new(),
        }
    }

    #[test]
    fn the_task_to_continue_is_the_latest_in_the_file_when_it_finished_its_turn() {
        let tasks = vec![
            task("t1", "src/booking", TaskState::Done, "2026-12-04T10:00:00Z"),
            task("t2", "src/booking", TaskState::Kept, "2026-12-04T11:00:00Z"),
            task("t3", "src/other", TaskState::Done, "2026-12-04T12:00:00Z"),
        ];
        assert_eq!(task_to_continue(&tasks, "src/booking").unwrap().id, "t2");
        assert_eq!(task_to_continue(&tasks, "src/other").unwrap().id, "t3");
        assert!(task_to_continue(&tasks, "src/third").is_none());
        let no_session = TaskRecord {
            session_id: None,
            ..tasks[0].clone()
        };
        assert!(task_to_continue(&[no_session], "src/booking").is_none());
    }

    #[test]
    fn when_the_latest_task_in_the_file_did_not_finish_its_turn_none_is_continued() {
        for latest in [
            TaskState::Undone,
            TaskState::Failed,
            TaskState::Stopped,
            TaskState::Interrupted,
            TaskState::Asking,
            TaskState::Waiting,
            TaskState::Running,
        ] {
            let tasks = vec![
                task("t1", "src/booking", TaskState::Done, "2026-12-04T10:00:00Z"),
                task("t2", "src/booking", latest, "2026-12-04T11:00:00Z"),
                task("t3", "src/other", TaskState::Done, "2026-12-04T12:00:00Z"),
            ];
            assert!(
                task_to_continue(&tasks, "src/booking").is_none(),
                "{:?}",
                tasks[1].state
            );
        }
    }

    #[test]
    fn jev_decides_the_offer_and_without_jev_only_a_new_task_is_offered() {
        let earlier = task("t1", "src/booking", TaskState::Done, "2026-12-04T10:00:00Z");
        let continues = MayContinue::of(&earlier, Some(&yes(0.8)));
        assert_eq!(
            continues.offer(),
            TaskOffer::Continues {
                task: "t1".into(),
                title: "rename Order to Purchase".into()
            }
        );
        assert_eq!(
            MayContinue::of(&earlier, Some(&yes(0.2))).offer(),
            TaskOffer::New
        );
        assert_eq!(
            MayContinue::of(&earlier, None).offer(),
            TaskOffer::NewSinceContinuingNeedsJev
        );
    }

    #[test]
    fn jev_reads_the_earlier_task_whole_and_how_far_the_answer_is_from_the_question() {
        let earlier = TaskRecord {
            note: Some("Renamed it in 16 files.".into()),
            ..task("t1", "src/booking", TaskState::Done, "2026-12-04T10:00:00Z")
        };
        let question = continues_question(&region("src/booking", 9), &earlier);
        let names: Vec<&str> = question.context.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            ["text", "earlier_instruction", "where", "earlier_last_words"]
        );
        let waiting = WaitingQuestion {
            id: "q1".into(),
            text: "Keep the old table name?\nIt is used by reports.".into(),
            file: "src/booking".into(),
            line: 4,
        };
        let asked = answers_question(&region("src/booking", 9), &waiting);
        assert_eq!(
            asked.context[2].1,
            "text is in src/booking at line 9; the question is in the same file at line 4, 5 lines above"
        );
        assert_eq!(
            apart_text(&region("notes/x", 2), &waiting),
            "text is in notes/x at line 2; the question is in another file, src/booking at line 4"
        );
        let answers = AnswersQuestion::of(&waiting, &yes(0.7)).unwrap();
        assert_eq!(answers.title, "Keep the old table name?");
        assert!(answers.is_the_answer());
    }
}
