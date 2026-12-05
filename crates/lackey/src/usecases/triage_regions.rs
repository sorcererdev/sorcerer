//! Triage on idle: the person's changes to a file since the last look, cut into regions, each
//! new region classified (by a free rule, else by Jev in one batch, with the region's context:
//! its whole file, its section, the session's changes), and kept.

use std::path::Path;
use std::sync::Arc;

use sorcerer_core::Cancel;
use sorcerer_core::ports::ledger::Ledger;
use sorcerer_models::ports::decider::Decider;

use sorcerer_core::domain::unit::Span;
use sorcerer_models::domain::decide::{Question, Weighed};

use crate::domain::budget::{spent_today, triage_allows, triage_spent_today};
use crate::domain::config::LackeyConfig;
use crate::domain::continuing::{
    AnswersQuestion, MayContinue, WaitingQuestion, answers_question, continues_question,
    task_to_continue,
};
use crate::domain::cutting::{persons_changed_lines, persons_words_in, regions_of};
use crate::domain::jev_window::JevWindow;
use crate::domain::region::Region;
use crate::domain::region_record::RegionRecord;
use crate::domain::task::TaskRecord;
use crate::domain::triage::{Kind, Triaged, free_kind, questions_for, verdict_of};
use crate::domain::triage_context::{SessionDiffs, context_of, latest_change};
use crate::ports::clock::Clock;
use crate::ports::region_store::RegionStore;
use crate::ports::session_changes::SessionChanges;
use crate::ports::syntax::Syntax;

/// What triage runs with.
pub struct TriageDeps {
    pub syntax: Arc<dyn Syntax>,
    pub regions: Arc<dyn RegionStore>,
    /// Jev; none when its key is not set, and then only the free rules classify.
    pub decider: Option<Arc<dyn Decider>>,
    /// The session's changes, fenced files left out; none, and Jev reads only the file.
    pub session: Option<Arc<dyn SessionChanges>>,
    pub ledger: Arc<dyn Ledger>,
    pub clock: Arc<dyn Clock>,
    pub config: LackeyConfig,
    /// The tasks as they stand, for the two questions about them (`continuing.rs`).
    pub tasks: TasksNow,
}

/// The tasks as triage needs them: the finished ones a new instruction may continue, and the
/// question one waits on.
#[derive(Debug, Clone, Default)]
pub struct TasksNow {
    /// Every task, the last record of each.
    pub tasks: Vec<TaskRecord>,
    /// The question a task waits on, the latest asked when several do; none when no task
    /// waits.
    pub waiting: Option<WaitingQuestion>,
}

/// A file's text at the last look and now, and the lines tools landed in it a moment ago.
pub struct Look<'a> {
    /// Relative to the root, with `/`.
    pub file: &'a str,
    pub before: &'a str,
    pub after: &'a str,
    /// Trimmed lines Sorcerer's servers landed in the file lately, in order: not the person's.
    pub landed_by_tools: &'a [String],
    /// The lines (from 1) of an open question in this file and of the answer typed under it.
    /// They are the question's by the rule of position: never triaged, so a typed answer is
    /// never offered as a new task and costs no call.
    pub talk: &'a [Span],
}

/// What a triage gives back.
pub struct Triage {
    /// The records of the regions now in the file that lackey acts on, old and new.
    pub acted_on: Vec<RegionRecord>,
    /// Whether Jev could read what it was asked; when it could not, nothing it would have
    /// classified is kept, and the person is told (see `Server::triage`).
    pub jev_window: JevWindow,
}

/// Classifies the regions the change makes and keeps them; gives back the records of the
/// regions now in the file that lackey acts on, old and new, and whether Jev could not read
/// the request.
///
/// 1. Cut: the lines the person changed (not a tool's, not reflowed or moved:
///    `persons_changed_lines`) over the file's shape (`regions_of`).
/// 2. A region already kept (same file, same text) is not asked again, and one on an open
///    question's lines or the answer typed under it (`Look::talk`) is not asked at all.
/// 3. A free rule classifies what it can (a stub is an instruction).
/// 4. The rest goes to Jev as one batch, each region with its context (`context_of`: the lines
///    around it, its section, the session's changes and this change), when the triage cap and
///    the day's cap allow; when they do not, or there is no Jev, the rest stays unclassified
///    (and is asked at its next change). A request larger than Jev can read keeps nothing
///    either, and the triage says so (`JevWindow::Exceeded`). While a task waits on its
///    question, each region is also asked whether it answers it (`answers_open_question`).
/// 5. An instruction written in the file of a task that finished its turn is asked whether it
///    carries that task on (`continues`), in one more batch; without Jev it keeps the earlier
///    task with no word from Jev, and the offer says continuing needs Jev.
///
/// Example: a new sentence in a docstring is a hunk region; Jev says claim 0.91, addressed 0.82,
/// and it is kept as a claim to check on save.
pub fn triage_change(look: &Look, deps: &TriageDeps, cancel: &Cancel) -> Triage {
    let changed = persons_changed_lines(look.before, look.after, look.landed_by_tools);
    let (by_rule, for_jev) = regions_to_triage(look, deps, &changed);
    let asked = asked_of_jev(&for_jev, look, deps, cancel);
    let jev_window = match &asked {
        Ok(_) => JevWindow::Fitted,
        Err(TooLargeForJev) => JevWindow::Exceeded,
    };
    let triaged = by_rule
        .into_iter()
        .map(|region| {
            let triaged = free_kind(&region).expect("partitioned by the rule");
            (region, triaged)
        })
        .chain(asked.unwrap_or_default());
    let now = deps.clock.now();
    let records: Vec<RegionRecord> = with_continuing(triaged.collect(), look.file, deps, cancel)
        .into_iter()
        .map(|(region, triaged)| RegionRecord {
            persons_words: persons_words_in(&region, &changed, look.after, look.landed_by_tools),
            region,
            triaged,
            reply: None,
            dismissed: false,
            at: now,
        })
        .collect();
    let _ = deps.regions.put(&records);
    Triage {
        acted_on: acted_on_in(look.file, look.after, deps),
        jev_window,
    }
}

/// The regions of the change that are not kept yet and not an open question's talk, split into
/// those a free rule classifies and those for Jev.
fn regions_to_triage(
    look: &Look,
    deps: &TriageDeps,
    changed: &[Span],
) -> (Vec<Region>, Vec<Region>) {
    let shape = deps.syntax.shape(Path::new(look.file), look.after);
    regions_of(look.file, look.after, changed, &shape)
        .into_iter()
        .filter(|region| deps.regions.get(&region.id).is_none())
        .filter(|region| !is_talk(region, look))
        .partition(|region| free_kind(region).is_some())
}

/// Whether a region stands on an open question's lines or the answer typed under it.
fn is_talk(region: &Region, look: &Look) -> bool {
    let lines = region.found_in(look.after).unwrap_or(region.lines);
    look.talk
        .iter()
        .any(|talk| lines.start <= talk.end && talk.start <= lines.end)
}

/// The regions Jev classified, each with its verdict (and, while a task waits on its question,
/// whether it answers it); none when the caps or Jev say no. An error only when the request is
/// larger than Jev can read (`Error::TooLong`).
fn asked_of_jev(
    regions: &[Region],
    look: &Look,
    deps: &TriageDeps,
    cancel: &Cancel,
) -> Result<Vec<(Region, Triaged)>, TooLargeForJev> {
    let Some(decider) = &deps.decider else {
        return Ok(Vec::new());
    };
    if regions.is_empty() || !triage_affordable(deps) {
        return Ok(Vec::new());
    }
    let session = deps
        .session
        .as_ref()
        .map_or_else(SessionDiffs::default, |session| session.diffs(look.file));
    let latest = latest_change(look.file, look.before, look.after);
    let waiting = deps.tasks.waiting.as_ref();
    let questions: Vec<Question> = regions
        .iter()
        .flat_map(|region| {
            let context = context_of(region, look.after, &session, &latest);
            questions_for(region, &context)
                .into_iter()
                .chain(waiting.map(|waiting| answers_question(region, waiting)))
        })
        .collect();
    let answers = match decider.ask(&questions, cancel) {
        Ok(answers) => answers,
        Err(sorcerer_models::Error::TooLong { .. }) => return Err(TooLargeForJev),
        Err(_) => return Ok(Vec::new()),
    };
    let per_region = KIND_QUESTIONS + usize::from(waiting.is_some());
    Ok(regions
        .iter()
        .zip(answers.chunks(per_region))
        .map(|(region, answers)| (region.clone(), verdict_with_answer(answers, waiting)))
        .collect())
}

/// How many questions [`questions_for`] asks of each region.
const KIND_QUESTIONS: usize = 4;

/// A region's verdict from its four answers, and whether it answers the waiting question from
/// the fifth, when one was asked.
fn verdict_with_answer(answers: &[Weighed], waiting: Option<&WaitingQuestion>) -> Triaged {
    let (kind_answers, rest) = answers.split_at(KIND_QUESTIONS.min(answers.len()));
    Triaged {
        answers: waiting
            .zip(rest.first())
            .and_then(|(waiting, answer)| AnswersQuestion::of(waiting, answer)),
        ..verdict_of(kind_answers)
    }
}

/// The triaged regions, each instruction among them told whether it carries on the latest task
/// asked in this file, when that task finished its turn: Jev's word when it can be asked, else
/// none.
fn with_continuing(
    triaged: Vec<(Region, Triaged)>,
    file: &str,
    deps: &TriageDeps,
    cancel: &Cancel,
) -> Vec<(Region, Triaged)> {
    let Some(earlier) = task_to_continue(&deps.tasks.tasks, file) else {
        return triaged;
    };
    let is_instruction = |triaged: &Triaged| triaged.kind == Some(Kind::Instruction);
    let instructions: Vec<&Region> = triaged
        .iter()
        .filter(|(_, triaged)| is_instruction(triaged))
        .map(|(region, _)| region)
        .collect();
    let mut answers = continues_answers(&instructions, earlier, deps, cancel).into_iter();
    triaged
        .into_iter()
        .map(|(region, triaged)| {
            if !is_instruction(&triaged) {
                return (region, triaged);
            }
            let continues = Some(MayContinue::of(earlier, answers.next().as_ref()));
            (
                region,
                Triaged {
                    continues,
                    ..triaged
                },
            )
        })
        .collect()
}

/// Jev's answers to `continues` for each instruction, in order; none when Jev cannot be asked
/// (no key, the caps, a failed call).
fn continues_answers(
    instructions: &[&Region],
    earlier: &TaskRecord,
    deps: &TriageDeps,
    cancel: &Cancel,
) -> Vec<Weighed> {
    let Some(decider) = &deps.decider else {
        return Vec::new();
    };
    if instructions.is_empty() || !triage_affordable(deps) {
        return Vec::new();
    }
    let questions: Vec<Question> = instructions
        .iter()
        .map(|region| continues_question(region, earlier))
        .collect();
    decider.ask(&questions, cancel).unwrap_or_default()
}

/// The request was over what Jev can read, even with its long context.
struct TooLargeForJev;

fn triage_affordable(deps: &TriageDeps) -> bool {
    let errands = deps
        .ledger
        .read()
        .map(|rows| rows.errands)
        .unwrap_or_default();
    let (now, offset) = (deps.clock.now(), deps.clock.offset());
    triage_allows(
        triage_spent_today(&errands, now, offset),
        spent_today(&errands, now, offset),
        &deps.config,
    )
}

/// The kept records of the file that lackey acts on and whose text is still in it.
pub fn acted_on_in(file: &str, text: &str, deps: &TriageDeps) -> Vec<RegionRecord> {
    deps.regions
        .of_file(file)
        .into_iter()
        .filter(|record| record.acting_kind().is_some() && record.region.found_in(text).is_some())
        .collect()
}
