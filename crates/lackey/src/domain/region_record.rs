//! What lackey knows of each region it looked at (`regions.json`): Jev's answers, the
//! answer or the verdict once it is given, and whether the person dismissed it. A region at the
//! same text is never asked about twice.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sorcerer_core::domain::versioned::Versioned;
use sorcerer_core::ports::view::CodebaseView;

use crate::domain::continuing::{AnswersQuestion, MayContinue, TaskOffer};
use crate::domain::placement::{Placed, Placement};
use crate::domain::region::Region;
use crate::domain::rests_on::RestsOn;
use crate::domain::triage::{Kind, Triaged};

/// One region and what became of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegionRecord {
    pub region: Region,
    pub triaged: Triaged,
    pub reply: Option<Reply>,
    pub dismissed: bool,
    pub at: DateTime<Utc>,
    /// The person's ask in the region, which an offer quotes: the run of lines (up to a blank
    /// line) holding the change of the look that cut it, whole, without lackey's own lines
    /// and an older block above (`persons_words_in`). A record written before there was one
    /// has none (the region's text is quoted).
    #[serde(default)]
    pub persons_words: Option<String>,
}

/// The answer to a question, or the verdict on a claim.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    pub verdict: ReplyVerdict,
    /// The answer, or why the claim does (not) hold.
    pub text: String,
    /// The code it rests on: a file relative to the root and a line, from 1.
    pub citations: Vec<(String, u32)>,
    pub cost_usd: f64,
    pub seconds: f64,
    /// Whether the research call said the answer is long.
    pub long: bool,
    /// Where an answer was placed; `None` for a verdict, and for an answer kept before
    /// placement, which waits on its mark.
    #[serde(default)]
    pub placed: Option<Placed>,
    /// The code a claim's verdict rested on when it was given: the cited lines, or the cited
    /// files when no line could be pinned down. `None` for a verdict kept by an older version
    /// and for an answer, which is not checked again; `Some` of none when the checker cited
    /// nothing it could read.
    #[serde(default)]
    pub rests_on: Option<Vec<RestsOn>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReplyVerdict {
    Answered,
    Holds,
    DoesNotHold,
    CannotTell,
    /// The call failed: the line says why, and the next save asks again.
    Failed,
}

impl RegionRecord {
    /// What *do this* offers for this instruction.
    pub fn task_offer(&self) -> TaskOffer {
        self.triaged
            .continues
            .as_ref()
            .map_or(TaskOffer::New, MayContinue::offer)
    }

    /// The words an offer quotes: what the person changed in the region, else its whole text.
    pub fn words_to_quote(&self) -> &str {
        self.persons_words.as_deref().unwrap_or(&self.region.text)
    }

    /// The kind lackey acts on, unless the person dismissed it.
    pub fn acting_kind(&self) -> Option<Kind> {
        (!self.dismissed).then_some(self.triaged.kind).flatten()
    }

    /// Whether the region is something to do: an instruction, or a claim about intended
    /// behaviour that does not hold (an instruction in disguise). Text Jev took for the answer
    /// to a question is neither, whatever kind Jev gave it beside.
    pub fn offers_a_task(&self) -> bool {
        if self.was_taken_for_an_answer() {
            return false;
        }
        match self.acting_kind() {
            Some(Kind::Instruction) => true,
            Some(Kind::Claim) => self
                .reply
                .as_ref()
                .is_some_and(|reply| reply.verdict == ReplyVerdict::DoesNotHold),
            _ => false,
        }
    }

    /// Whether Jev took the region for the answer to a question a task waited on (design
    /// 2.6). Such text is the person's side of a conversation with the agent: while the
    /// question is open it offers itself as the answer, and it is never offered as a task nor
    /// answered or checked on save, also not once the question is answered. Otherwise an
    /// answer just sent (`# keep the table as it is`, which reads as an instruction) would be
    /// offered as a new task on the same line.
    pub fn was_taken_for_an_answer(&self) -> bool {
        self.triaged
            .answers
            .as_ref()
            .is_some_and(AnswersQuestion::is_the_answer)
    }

    /// Whether it waits for an answer on save: a question or a claim with none yet, or whose
    /// last call failed. Text Jev took for the answer to a question waits for none.
    pub fn waits_for_a_reply(&self) -> bool {
        let unanswered = self
            .reply
            .as_ref()
            .is_none_or(|reply| reply.verdict == ReplyVerdict::Failed);
        let asks = matches!(self.acting_kind(), Some(Kind::Question | Kind::Claim));
        asks && unanswered && !self.was_taken_for_an_answer()
    }

    /// Whether a claim's verdict is out of date: the code it rested on reads differently now,
    /// or it was kept before verdicts remembered that code (checked once more, then it is).
    /// A verdict that failed waits for a reply instead, and an answer is never out of date.
    ///
    /// Example: "does not hold" because `cancel` had no caller, and the caller has since been
    /// written: the cited lines changed, so the claim is checked again.
    pub fn verdict_is_out_of_date(&self, view: &dyn CodebaseView) -> bool {
        self.claim_verdict().is_some_and(|reply| {
            reply
                .rests_on
                .as_ref()
                .is_none_or(|code| code.iter().any(|piece| !piece.is_unchanged_in(view)))
        })
    }

    /// The reply, when the region is a claim (not taken for an answer) that has a verdict.
    fn claim_verdict(&self) -> Option<&Reply> {
        let is_a_claim = self.acting_kind() == Some(Kind::Claim) && !self.was_taken_for_an_answer();
        self.reply.as_ref().filter(|reply| {
            is_a_claim
                && matches!(
                    reply.verdict,
                    ReplyVerdict::Holds | ReplyVerdict::DoesNotHold | ReplyVerdict::CannotTell
                )
        })
    }
}

/// Every region record, by id.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RegionRecords {
    pub regions: BTreeMap<String, RegionRecord>,
}

impl Versioned for RegionRecords {
    const VERSION: u32 = 1;
}

/// One line of `labels.jsonl`: what Jev said a region was, and what the person says it was.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Label {
    pub region: Region,
    pub jev: Option<(Kind, f64)>,
    pub acted_as: Option<Kind>,
    /// The person's answer: a kind, or `None` for "nothing".
    pub person: Option<Kind>,
    /// `label`, `dismiss`, or an overrule of a placement: `put-inline`, `move-to-note`.
    pub how: String,
    pub at: DateTime<Utc>,
    /// For an overrule: where Jev put the answer and where the person moved it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<PlacementLabel>,
}

/// The person's word on a placement: Jev found the answer inline this likely, and the person
/// moved it there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlacementLabel {
    pub asked: String,
    pub reply: String,
    pub jev_inline: Option<f64>,
    pub person: Placement,
}
