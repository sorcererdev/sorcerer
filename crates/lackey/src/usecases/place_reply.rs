//! Placing a reply: one question to Jev (`placement`), and the reply written where its answer
//! says, so it lands with no keypress (R4). Without Jev, nothing is placed (R6): the reply
//! waits on a mark on the asking line, with both overrule actions.

use std::sync::Arc;

use sorcerer_core::Cancel;
use sorcerer_core::ports::ledger::Ledger;
use sorcerer_models::domain::decide::Weighed;
use sorcerer_models::ports::decider::Decider;

use crate::domain::budget::{spent_today, triage_allows, triage_spent_today};
use crate::domain::config::LackeyConfig;
use crate::domain::jev_window::JevWindow;
use crate::domain::placement::{
    InlineFit, Placed, Placement, ReplyPlace, ReplyToPlace, inline_likelihood, origin_line_text,
    placement_of, placement_question,
};
use crate::ports::clock::Clock;
use crate::ports::reply_places::ReplyPlaces;

/// What placing runs with.
pub struct PlaceDeps {
    /// Jev, recording its calls under the verb `place`; none when its key is not set.
    pub decider: Option<Arc<dyn Decider>>,
    pub ledger: Arc<dyn Ledger>,
    pub clock: Arc<dyn Clock>,
    pub config: LackeyConfig,
    /// Where this reply can be written.
    pub places: Arc<dyn ReplyPlaces>,
}

/// Who wrote a reply and what it cost, for its origin line: `sonnet` and $0.02 for an answer,
/// `task t3` and no cost of its own for a task's.
#[derive(Debug, Clone, PartialEq)]
pub struct Origin {
    pub by: String,
    pub cost_usd: Option<f64>,
}

/// A reply placed, and whether Jev could read what it was asked about it.
pub struct PlacedReply {
    pub placed: Placed,
    /// `Exceeded` when the reply and its question were larger than Jev can read: the reply
    /// waits on its mark, and the person is told (see `Server::say_reply_too_large`).
    pub jev_window: JevWindow,
}

/// Places one reply and says where it went; `None` for an empty reply, which is nothing.
///
/// 1. Ask Jev where it goes, when Jev is there and the triage cap and the day's cap allow
///    (placement counts under `triage_per_day`).
/// 2. Code decides from Jev's answer (`placement_of`): inline at 0.5 or more, when the reply
///    fits there.
/// 3. Write it there with its origin line (`write_as`).
/// 4. No answer from Jev: it waits on its mark. When Jev could not read it, that is said
///    (`JevWindow::Exceeded`); nothing is cut to make it fit.
///
/// Example: Jev finds `Tax is added at checkout.` inline at 0.8; it is written under the
/// question as `# Tax is added at checkout.` and `# — lackey · sonnet · $0.02 · 2026-12-03`.
pub fn place_reply(
    reply: &ReplyToPlace,
    fit: InlineFit,
    origin: &Origin,
    deps: &PlaceDeps,
    cancel: &Cancel,
) -> Option<PlacedReply> {
    if reply.reply.trim().is_empty() {
        return None;
    }
    let (weighed, jev_window) = asked_of_jev(reply, deps, cancel);
    let jev_inline = weighed.as_ref().and_then(inline_likelihood);
    let place = match weighed.and_then(|weighed| placement_of(&weighed, fit)) {
        Some(placement) => write_as(placement, &reply.reply, origin, deps),
        None => ReplyPlace::WaitsOnItsMark,
    };
    Some(PlacedReply {
        placed: Placed { place, jev_inline },
        jev_window,
    })
}

/// Jev's answer on where the reply goes, when Jev is there and the caps allow; none when it
/// is not asked or its call fails, and with it whether the request was larger than Jev can read.
fn asked_of_jev(
    reply: &ReplyToPlace,
    deps: &PlaceDeps,
    cancel: &Cancel,
) -> (Option<Weighed>, JevWindow) {
    let Some(decider) = deps.decider.as_ref().filter(|_| jev_affordable(deps)) else {
        return (None, JevWindow::Fitted);
    };
    match decider.ask(&[placement_question(reply)], cancel) {
        Ok(answers) => (answers.into_iter().next(), JevWindow::Fitted),
        Err(error) => (None, JevWindow::of_failure(&error)),
    }
}

/// The reply written where the placement says, with its origin line: what the overrule
/// actions (*Put inline*, *Move to a note*) run too. A write that cannot land leaves the reply
/// waiting on its mark.
pub fn write_as(
    placement: Placement,
    reply: &str,
    origin: &Origin,
    deps: &PlaceDeps,
) -> ReplyPlace {
    let day = deps
        .clock
        .now()
        .with_timezone(&deps.clock.offset())
        .date_naive();
    let origin = origin_line_text(&origin.by, origin.cost_usd, day);
    let reply = reply.trim();
    let written = match placement {
        Placement::Inline => deps
            .places
            .write_inline(reply, &origin)
            .map(|written| ReplyPlace::Inline { written }),
        Placement::NewBuffer => deps
            .places
            .write_note(reply, &origin)
            .map(|path| ReplyPlace::Note { path }),
    };
    written.unwrap_or(ReplyPlace::WaitsOnItsMark)
}

/// Whether Jev may be asked now: its spending (triage and placement) is under its cap and the
/// day's.
fn jev_affordable(deps: &PlaceDeps) -> bool {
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
