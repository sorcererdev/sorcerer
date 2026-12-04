//! Placing a reply: Jev's answer decides inline or a note, the reply is written there with its
//! origin line, and without Jev (no key, or its day's cap spent) nothing is placed. Jev is a
//! stub and the editor a desk that records; no model is called.
mod support;

use std::sync::{Arc, Mutex};

use lackey::domain::config::{LackeyConfig, PRODUCT};
use lackey::domain::jev_window::JevWindow;
use lackey::domain::placement::{
    AskedIn, InlineFit, PLACE_VERB, Placed, ReplyKind, ReplyPlace, ReplyToPlace,
};
use lackey::ports::reply_places::ReplyPlaces;
use lackey::usecases::place_reply::{Origin, PlaceDeps, PlacedReply, place_reply};
use sorcerer_core::Cancel;
use sorcerer_core::adapters::jsonl_ledger::JsonlLedger;
use sorcerer_core::domain::errand::Errand;
use sorcerer_core::ports::ledger::Ledger;
use sorcerer_models::ports::decider::Decider;
use support::{FixedClock, StubJev};

/// An editor that records what it was given to write and writes it all.
#[derive(Default)]
struct Desk {
    inline: Mutex<Vec<String>>,
    notes: Mutex<Vec<String>>,
}

impl ReplyPlaces for Desk {
    fn write_inline(&self, reply: &str, origin: &str) -> Option<String> {
        let written = format!("# {reply}\n# {origin}\n");
        self.inline.lock().unwrap().push(written.clone());
        Some(written)
    }

    fn write_note(&self, reply: &str, origin: &str) -> Option<String> {
        self.notes
            .lock()
            .unwrap()
            .push(format!("{reply}\n\n{origin}"));
        Some(".sorcerer/notes/2026-11-26-why.md".into())
    }
}

fn answer(text: &str) -> ReplyToPlace {
    ReplyToPlace {
        asked: "why is the tax not in here?".into(),
        reply: text.into(),
        kind: ReplyKind::Answer,
        options: None,
        asked_in: AskedIn::CodeComment,
        around: "> # why is the tax not in here?\n".into(),
    }
}

struct Placing {
    _dir: tempfile::TempDir,
    ledger: Arc<JsonlLedger>,
    desk: Arc<Desk>,
}

impl Placing {
    fn new() -> Placing {
        let dir = tempfile::TempDir::new().unwrap();
        let ledger = Arc::new(JsonlLedger::at(dir.path().join("ledger.jsonl")));
        Placing {
            _dir: dir,
            ledger,
            desk: Arc::new(Desk::default()),
        }
    }

    fn place(&self, reply: &ReplyToPlace, decider: Option<Arc<dyn Decider>>) -> Option<Placed> {
        self.placed_reply(reply, decider)
            .map(|placed| placed.placed)
    }

    fn placed_reply(
        &self,
        reply: &ReplyToPlace,
        decider: Option<Arc<dyn Decider>>,
    ) -> Option<PlacedReply> {
        let deps = PlaceDeps {
            decider,
            ledger: self.ledger.clone(),
            clock: Arc::new(FixedClock::thanksgiving()),
            config: LackeyConfig::default(),
            places: self.desk.clone(),
        };
        let origin = Origin {
            by: "sonnet".into(),
            cost_usd: Some(0.02),
        };
        place_reply(reply, InlineFit::Fits, &origin, &deps, &Cancel::default())
    }
}

#[test]
fn a_reply_jev_places_inline_is_written_under_what_was_asked_with_its_origin_line() {
    let placing = Placing::new();
    let jev = Arc::new(StubJev::saying("question", 0.9, 0.9).placing(0.8));
    let placed = placing.place(&answer("Tax is added at checkout."), Some(jev.clone()));
    let written = "# Tax is added at checkout.\n# \u{2014} lackey \u{b7} sonnet \u{b7} $0.02 \u{b7} 2026-11-26\n";
    assert_eq!(
        placed,
        Some(Placed {
            place: ReplyPlace::Inline {
                written: written.into()
            },
            jev_inline: Some(0.8),
        })
    );
    assert_eq!(jev.placements_asked().len(), 1);
}

#[test]
fn a_reply_jev_sends_to_a_buffer_is_written_in_a_note() {
    let placing = Placing::new();
    let jev = Arc::new(StubJev::saying("question", 0.9, 0.9).placing(0.2));
    let placed = placing.place(&answer("Step one.\n\n- a\n- b\n"), Some(jev));
    assert_eq!(
        placed.unwrap().place,
        ReplyPlace::Note {
            path: ".sorcerer/notes/2026-11-26-why.md".into()
        }
    );
    assert!(placing.desk.inline.lock().unwrap().is_empty());
    assert!(
        placing.desk.notes.lock().unwrap()[0].ends_with("$0.02 \u{b7} 2026-11-26"),
        "{:?}",
        placing.desk.notes
    );
}

#[test]
fn with_no_jev_or_its_cap_spent_nothing_is_placed() {
    let placing = Placing::new();
    let waits = Some(Placed {
        place: ReplyPlace::WaitsOnItsMark,
        jev_inline: None,
    });
    assert_eq!(placing.place(&answer("Yes."), None), waits);
    placing
        .ledger
        .append(&Errand {
            at: "2026-11-26T15:00:00Z".parse().unwrap(),
            product: PRODUCT.into(),
            verb: PLACE_VERB.into(),
            model: "jev".into(),
            provider: "jev".into(),
            cost_usd: Some(0.20),
            input_tokens: 0,
            output_tokens: 0,
            seconds: 1.0,
            ok: true,
            note: None,
        })
        .unwrap();
    let jev = Arc::new(StubJev::saying("question", 0.9, 0.9).placing(0.8));
    assert_eq!(placing.place(&answer("Yes."), Some(jev.clone())), waits);
    assert!(jev.placements_asked().is_empty(), "the cap is spent");
    assert!(placing.desk.inline.lock().unwrap().is_empty());
    assert!(placing.desk.notes.lock().unwrap().is_empty());
}

#[test]
fn an_empty_reply_is_nothing_and_jev_is_not_asked() {
    let placing = Placing::new();
    let jev = Arc::new(StubJev::saying("question", 0.9, 0.9).placing(0.8));
    assert_eq!(placing.place(&answer("  \n"), Some(jev.clone())), None);
    assert!(jev.placements_asked().is_empty());
}

/// A Jev whose every request is over what it can read.
struct TooLargeJev;

impl Decider for TooLargeJev {
    fn ask(
        &self,
        _: &[sorcerer_models::domain::decide::Question],
        _: &Cancel,
    ) -> sorcerer_models::Result<Vec<sorcerer_models::domain::decide::Weighed>> {
        Err(sorcerer_models::Error::TooLong {
            provider: "jev".into(),
            why: "the request is larger than Jev can read, even with the long context".into(),
        })
    }
}

#[test]
fn a_reply_larger_than_jev_can_read_waits_on_its_mark_and_says_so() {
    let placing = Placing::new();
    let long_reply = "A line of the reply.\n".repeat(5_000);
    let placed = placing
        .placed_reply(&answer(&long_reply), Some(Arc::new(TooLargeJev)))
        .unwrap();
    assert_eq!(placed.placed.place, ReplyPlace::WaitsOnItsMark);
    assert_eq!(placed.jev_window, JevWindow::Exceeded);
    assert!(placing.desk.inline.lock().unwrap().is_empty());
    assert!(placing.desk.notes.lock().unwrap().is_empty());
}
