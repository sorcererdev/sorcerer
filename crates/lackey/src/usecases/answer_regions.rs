//! On save: each question in the file answered by one read-only research call, each claim
//! checked by models' claim checker (haiku first, Jev's guards, sonnet on doubt). Both are kept
//! on the region, so a region is answered once; a call that failed is asked again at the next
//! save, and a claim is checked again when the code its verdict rested on has changed (a failed
//! re-check keeps the earlier verdict). The watch is told when each call begins and ends, so
//! the editor can show it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sorcerer_core::Cancel;
use sorcerer_core::domain::fences::Fences;
use sorcerer_core::domain::language::Languages;
use sorcerer_core::domain::paths::forward_slashes;
use sorcerer_core::domain::unit::Span;
use sorcerer_core::ports::ledger::Ledger;
use sorcerer_core::ports::view::CodebaseView;
use sorcerer_models::domain::claim::{Checked, Citation, Claim, ClaimKind, Escalation, Verdict};
use sorcerer_models::domain::research::{Research, Tool};
use sorcerer_models::ports::decider::Decider;
use sorcerer_models::ports::researcher::Researcher;
use sorcerer_models::usecases::check_claim::{CheckClaimDeps, check_claim};

use crate::domain::answer_prompt::{question_prompt, read_answer};
use crate::domain::budget::{day_allows, spent_today};
use crate::domain::config::{LackeyConfig, PRODUCT};
use crate::domain::region_record::{RegionRecord, Reply, ReplyVerdict};
use crate::domain::rests_on::RestsOn;
use crate::domain::triage::Kind;
use crate::ports::clock::Clock;
use crate::ports::region_store::RegionStore;
use crate::ports::reply_watch::ReplyWatch;

/// The verb a question's research call is recorded under.
pub const ANSWER_VERB: &str = "answer";
/// The most one answer may spend, in dollars, and how long it may take. A sonnet answer that
/// reads a few files costs about $0.10 (measured 2026-11-27: $0.096), so the cap leaves room
/// for one that reads more; `claude -p` stops itself at the cap and the answer fails.
const ANSWER_CAP: f64 = 0.25;
const ANSWER_TIMEOUT: Duration = Duration::from_secs(120);
/// The model a question is answered on.
pub const ANSWER_MODEL: &str = "sonnet";

/// What answering runs with.
pub struct AnswerDeps {
    /// The researcher on the project's provider; none when there is no provider.
    pub researcher: Option<Arc<dyn Researcher>>,
    pub decider: Option<Arc<dyn Decider>>,
    pub fences: Fences,
    /// The project as on disk (a save has just written the file).
    pub view: Arc<dyn CodebaseView>,
    pub languages: Languages,
    pub regions: Arc<dyn RegionStore>,
    pub ledger: Arc<dyn Ledger>,
    pub clock: Arc<dyn Clock>,
    pub config: LackeyConfig,
    pub watch: Arc<dyn ReplyWatch>,
}

/// Answers the questions and checks the claims of a saved file that wait for a reply, while the
/// day's budget allows; gives back the records it replied to.
///
/// Example: a saved claim "Cancelling less than two hours before the slot should be refused."
/// that the code does not do comes back `does-not-hold` with the line it rests on, and so also
/// offers a task.
pub fn answer_saved(
    file: &str,
    text: &str,
    deps: &AnswerDeps,
    cancel: &Cancel,
) -> Vec<RegionRecord> {
    let Some(researcher) = &deps.researcher else {
        return Vec::new();
    };
    let waiting: Vec<RegionRecord> = deps
        .regions
        .of_file(file)
        .into_iter()
        .filter(|record| needs_a_reply(record, deps) && record.region.found_in(text).is_some())
        .collect();
    let mut replied = Vec::new();
    for record in waiting {
        if cancel.is_cancelled() || !day_affordable(deps) {
            break;
        }
        if !deps.watch.begins(&record) {
            continue;
        }
        let reply =
            still_needing_a_reply(&record, deps).and_then(|record| match record.acting_kind() {
                Some(Kind::Question) => Some(answered(&record, researcher.as_ref(), cancel)),
                Some(Kind::Claim) => Some(checked(&record, researcher.as_ref(), deps, cancel)),
                _ => None,
            });
        let Some(reply) = reply.filter(|reply| !replaces_a_verdict_with_a_failure(&record, reply))
        else {
            deps.watch.ends(&record);
            continue;
        };
        let record = RegionRecord {
            reply: Some(reply),
            ..record
        };
        let _ = deps.regions.put(std::slice::from_ref(&record));
        deps.watch.ends(&record);
        replied.push(record);
    }
    replied
}

/// Whether a failed call would overwrite a verdict already kept: it does not, so a model error
/// or a refused budget on a re-check leaves the earlier verdict (and its task offer) standing.
fn replaces_a_verdict_with_a_failure(record: &RegionRecord, reply: &Reply) -> bool {
    reply.verdict == ReplyVerdict::Failed
        && record
            .reply
            .as_ref()
            .is_some_and(|kept| kept.verdict != ReplyVerdict::Failed)
}

/// Whether the region waits for a reply, or holds a claim's verdict that the code it rests on
/// has outdated (it is checked again and the new verdict replaces the old).
fn needs_a_reply(record: &RegionRecord, deps: &AnswerDeps) -> bool {
    record.waits_for_a_reply() || record.verdict_is_out_of_date(deps.view.as_ref())
}

/// The region as stored now, if it still needs a reply: a save that started while another was
/// answering found it so, and the other may have replied since.
fn still_needing_a_reply(record: &RegionRecord, deps: &AnswerDeps) -> Option<RegionRecord> {
    deps.regions
        .get(&record.region.id)
        .filter(|stored| needs_a_reply(stored, deps))
}

fn day_affordable(deps: &AnswerDeps) -> bool {
    let errands = deps
        .ledger
        .read()
        .map(|rows| rows.errands)
        .unwrap_or_default();
    day_allows(
        spent_today(&errands, deps.clock.now(), deps.clock.offset()),
        &deps.config,
    )
}

/// One research call answering the question.
fn answered(record: &RegionRecord, researcher: &dyn Researcher, cancel: &Cancel) -> Reply {
    let started = Instant::now();
    let research = Research {
        product: PRODUCT.into(),
        verb: ANSWER_VERB.into(),
        prompt: question_prompt(&record.region),
        model: ANSWER_MODEL.into(),
        tools: vec![Tool::Read, Tool::Grep, Tool::Glob],
        cap_usd: ANSWER_CAP,
        timeout: ANSWER_TIMEOUT,
    };
    match researcher.research(research, cancel) {
        Ok(researched) => {
            let (text, long, citations) = read_answer(&researched.answer);
            Reply {
                verdict: ReplyVerdict::Answered,
                text,
                citations,
                cost_usd: researched.errand.cost_usd.unwrap_or(0.0),
                seconds: started.elapsed().as_secs_f64(),
                long,
                placed: None,
                rests_on: None,
            }
        }
        Err(why) => failed(why.to_string(), started),
    }
}

/// The claim checked by models' cascade, about the region's own lines.
fn checked(
    record: &RegionRecord,
    researcher: &dyn Researcher,
    deps: &AnswerDeps,
    cancel: &Cancel,
) -> Reply {
    let started = Instant::now();
    let claim = Claim {
        statement: record.region.text.trim().to_string(),
        about: vec![Citation {
            file: PathBuf::from(&record.region.file),
            lines: record.region.lines,
            print: None,
        }],
        kind: ClaimKind::Code,
    };
    let mut check = CheckClaimDeps::defaults(
        researcher,
        deps.decider.as_deref(),
        &deps.fences,
        deps.view.as_ref(),
        PRODUCT,
    );
    check.languages = Some(&deps.languages);
    match check_claim(&claim, &check, cancel) {
        Ok(checked) => Reply {
            verdict: match checked.verdict {
                Verdict::Right => ReplyVerdict::Holds,
                Verdict::Wrong => ReplyVerdict::DoesNotHold,
                Verdict::CannotTell => ReplyVerdict::CannotTell,
            },
            text: checked_text(&checked),
            citations: checked
                .citations
                .iter()
                .map(|citation| (forward_slashes(&citation.file), first_line(citation.lines)))
                .collect(),
            cost_usd: checked
                .errands
                .iter()
                .filter_map(|errand| errand.cost_usd)
                .sum(),
            seconds: started.elapsed().as_secs_f64(),
            long: false,
            placed: None,
            rests_on: Some(code_the_verdict_rests_on(&checked, deps)),
        },
        Err(why) => failed(why.to_string(), started),
    }
}

/// The code the verdict rests on as it reads now: each cited place, or when none could be
/// pinned down, each file the checker cited that can be read.
///
/// Example: a verdict citing `src/orders.py` lines 12 to 30 rests on those lines; one whose
/// citation named no place that exists rests on the whole of the files it named.
fn code_the_verdict_rests_on(checked: &Checked, deps: &AnswerDeps) -> Vec<RestsOn> {
    if checked.citations.is_empty() {
        return checked
            .cited
            .iter()
            .filter_map(|cited| deps.fences.relative(Path::new(&cited.raw.path)))
            .filter_map(|file| {
                let text = deps.view.text(&file).ok()?;
                Some(RestsOn::whole_file(&forward_slashes(&file), &text))
            })
            .collect();
    }
    checked
        .citations
        .iter()
        .filter_map(|citation| {
            let text = deps.view.text(&citation.file).ok()?;
            Some(RestsOn::lines_of(
                &forward_slashes(&citation.file),
                citation.lines,
                &text,
            ))
        })
        .collect()
}

/// The checker's reason, and when Jev could not read its guards' questions (so the strong
/// model checked), a last paragraph saying so.
///
/// Example: `cancel returns None on a missing order (src/orders.py:12).\n\nChecked by the
/// strong model: the cited code was larger than Jev can read, so Jev did not vouch for the
/// first check.`
fn checked_text(checked: &Checked) -> String {
    match checked.escalation {
        Escalation::JevCouldNotRead => format!("{}\n\n{JEV_COULD_NOT_READ_TEXT}", checked.why),
        Escalation::No | Escalation::ToTheStrongModel => checked.why.clone(),
    }
}

const JEV_COULD_NOT_READ_TEXT: &str = "Checked by the strong model: the cited code was larger than Jev can read, so Jev did not vouch for the first check.";

fn first_line(lines: Span) -> u32 {
    lines.start
}

fn failed(why: String, started: Instant) -> Reply {
    Reply {
        verdict: ReplyVerdict::Failed,
        text: why,
        citations: Vec::new(),
        cost_usd: 0.0,
        seconds: started.elapsed().as_secs_f64(),
        long: false,
        placed: None,
        rests_on: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checked(escalation: Escalation) -> Checked {
        Checked {
            verdict: Verdict::Right,
            why: "it does".into(),
            citations: Vec::new(),
            cited: Vec::new(),
            escalation,
            errands: Vec::new(),
        }
    }

    #[test]
    fn a_reply_says_when_jev_could_not_read_the_guards() {
        assert_eq!(
            checked_text(&checked(Escalation::ToTheStrongModel)),
            "it does"
        );
        assert_eq!(
            checked_text(&checked(Escalation::JevCouldNotRead)),
            format!("it does\n\n{JEV_COULD_NOT_READ_TEXT}")
        );
    }
}
