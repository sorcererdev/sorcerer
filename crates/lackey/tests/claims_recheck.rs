//! A claim's verdict is kept on its region and is checked again when the code it rested on
//! changes: checked once, free while the cited code stands, checked again (and replaced) when a
//! cited file changes. A researcher that counts its calls and Jev's stub stand in for the models.
mod support;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lackey::domain::region_record::RegionRecords;
use serde_json::json;
use sorcerer_core::Cancel;
use sorcerer_models::domain::research::{Research, Researched};
use sorcerer_models::ports::researcher::Researcher;
use support::{Doubles, ScriptedAgent, Served, StubJev, StubResearcher, TempProject, served};

const FILE: &str = "src/cancel_booking.py";
const POLICY: &str = "src/policy.py";
const CLAIM_LINE: u32 = 5;
const CANCEL: &str = "class CancelBooking:\n    def handle(self, booking_id):\n        \"\"\"Cancel a booking.\n\n        Cancelling less than two hours before the slot should be refused.\n        \"\"\"\n        self.bookings.delete(booking_id)\n";
const WITHOUT_CLAIM: &str = "class CancelBooking:\n    def handle(self, booking_id):\n        \"\"\"Cancel a booking.\n\n        \"\"\"\n        self.bookings.delete(booking_id)\n";
const POLICY_BEFORE: &str = "def too_late(booking_id):\n    raise NotImplementedError\n";
const POLICY_AFTER: &str = "def too_late(booking_id):\n    return hours_until(booking_id) < 2\n";

/// Replies with each of its verdicts in turn, and counts the researches asked.
struct CountingResearcher {
    replies: Mutex<VecDeque<String>>,
    asked: AtomicUsize,
    down: AtomicBool,
}

impl CountingResearcher {
    fn saying(replies: &[String]) -> Arc<CountingResearcher> {
        Arc::new(CountingResearcher {
            replies: Mutex::new(replies.iter().cloned().collect()),
            asked: AtomicUsize::new(0),
            down: AtomicBool::new(false),
        })
    }

    /// Every research from now on fails instead of replying.
    fn goes_down(&self) {
        self.down.store(true, Ordering::SeqCst);
    }

    fn researches(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

impl Researcher for CountingResearcher {
    fn research(&self, research: Research, cancel: &Cancel) -> sorcerer_models::Result<Researched> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if self.down.load(Ordering::SeqCst) {
            return Err(sorcerer_models::Error::Reply {
                provider: "claude".into(),
                why: "the model is down".into(),
            });
        }
        let reply = self.replies.lock().unwrap().pop_front().unwrap();
        StubResearcher::replying(&reply).research(research, cancel)
    }
}

fn verdict(verdict: &str, why: &str) -> String {
    json!({
        "verdict": verdict,
        "why": why,
        "evidence": [{ "path": POLICY, "unit": null, "line": 2 }],
    })
    .to_string()
}

fn served_with(project: &TempProject, researcher: &Arc<CountingResearcher>) -> Served {
    let served = served(
        &project.root,
        Doubles {
            agent: Arc::new(ScriptedAgent::playing(Vec::new())),
            decider: Some(Arc::new(StubJev::saying("claim", 0.91, 0.82))),
            researcher: Some(researcher.clone()),
        },
    );
    served.open(FILE);
    served.settle(Duration::from_millis(100));
    served
}

struct Walk {
    project: TempProject,
    served: Served,
    researcher: Arc<CountingResearcher>,
}

/// A project whose claim cites `src/policy.py`; the researcher says "does not hold" first and
/// "holds" the second time it is asked. The claim is written and saved once.
fn a_claim_checked_once() -> Walk {
    let project = TempProject::with(&[(FILE, WITHOUT_CLAIM), (POLICY, POLICY_BEFORE)]);
    let researcher = CountingResearcher::saying(&[
        verdict("wrong", "too_late is not written yet"),
        verdict("right", "too_late compares the hours"),
    ]);
    let served = served_with(&project, &researcher);
    served.type_text(FILE, CANCEL);
    let walk = Walk {
        project,
        served,
        researcher,
    };
    walk.wait_for_state("Cancelling less than two hours");
    walk.save_and_wait_for("does not hold");
    walk
}

impl Walk {
    fn wait_for_state(&self, wanted: &str) {
        let deadline = std::time::Instant::now() + support::WAIT;
        while !self.project.state("regions.json").contains(wanted) {
            assert!(std::time::Instant::now() < deadline, "never held {wanted}");
            self.served.settle(Duration::from_millis(50));
        }
    }

    fn save_and_wait_for(&self, message: &str) {
        self.served.save(FILE);
        let marks = self.served.marks_until(FILE, |marks| {
            marks.iter().any(|mark| mark.message.starts_with(message))
        });
        assert!(
            marks
                .iter()
                .any(|mark| mark.range.start.line == CLAIM_LINE - 1)
        );
    }

    fn wait_for_researches(&self, wanted: usize) {
        let deadline = std::time::Instant::now() + support::WAIT;
        while self.researcher.researches() < wanted {
            assert!(
                std::time::Instant::now() < deadline,
                "never researched {wanted}"
            );
            self.served.settle(Duration::from_millis(50));
        }
    }

    fn kept_verdicts(&self) -> Vec<String> {
        let file: serde_json::Value =
            serde_json::from_str(&self.project.state("regions.json")).unwrap();
        let kept: RegionRecords = serde_json::from_value(file["data"].clone()).unwrap();
        kept.regions
            .values()
            .filter_map(|record| record.reply.as_ref())
            .map(|reply| reply.text.clone())
            .collect()
    }
}

#[test]
fn a_claim_is_checked_once_and_its_verdict_remembers_the_code_it_rests_on() {
    let walk = a_claim_checked_once();
    assert_eq!(walk.researcher.researches(), 1);
    assert!(walk.project.state("regions.json").contains("src/policy.py"));
    walk.served.stop();
}

#[test]
fn unchanged_code_costs_no_second_check() {
    let walk = a_claim_checked_once();
    walk.project.write("src/unrelated.py", "x = 1\n");
    walk.served.save(FILE);
    walk.served.settle(Duration::from_millis(500));
    walk.served.save(FILE);
    walk.served.settle(Duration::from_millis(500));
    assert_eq!(walk.researcher.researches(), 1);
    walk.served.stop();
}

#[test]
fn a_line_added_above_the_cited_code_costs_no_second_check() {
    let walk = a_claim_checked_once();
    walk.project
        .write(POLICY, &format!("# the policy\n\n{POLICY_BEFORE}"));
    walk.served.save(FILE);
    walk.served.settle(Duration::from_millis(500));
    assert_eq!(walk.researcher.researches(), 1);
    walk.served.stop();
}

#[test]
fn a_deleted_cited_file_checks_the_claim_again() {
    let walk = a_claim_checked_once();
    std::fs::remove_file(walk.project.root.join(POLICY)).unwrap();
    walk.served.save(FILE);
    walk.wait_for_researches(2);
    walk.served.stop();
}

#[test]
fn a_failed_re_check_keeps_the_earlier_verdict() {
    let walk = a_claim_checked_once();
    walk.researcher.goes_down();
    walk.project.write(POLICY, POLICY_AFTER);
    walk.served.save(FILE);
    walk.wait_for_researches(2);
    walk.served.settle(Duration::from_millis(500));
    assert_eq!(walk.kept_verdicts(), vec!["too_late is not written yet"]);
    walk.served.stop();
}

#[test]
fn changing_a_cited_file_checks_the_claim_again_and_the_new_verdict_replaces_the_old() {
    let walk = a_claim_checked_once();
    walk.project.write(POLICY, POLICY_AFTER);
    walk.save_and_wait_for("holds");
    assert_eq!(walk.researcher.researches(), 2);
    assert_eq!(walk.kept_verdicts(), vec!["too_late compares the hours"]);
    walk.served.stop();
}

#[test]
fn a_verdict_kept_by_an_older_version_is_checked_once_more() {
    let walk = a_claim_checked_once();
    let mut records: serde_json::Value =
        serde_json::from_str(&walk.project.state("regions.json")).unwrap();
    for record in records["data"]["regions"]
        .as_object_mut()
        .unwrap()
        .values_mut()
    {
        record["reply"].as_object_mut().unwrap().remove("rests_on");
    }
    walk.served.stop();
    walk.project
        .write(".sorcerer/state/lackey/regions.json", &records.to_string());

    let researcher = CountingResearcher::saying(&[verdict("wrong", "checked again")]);
    let served = served_with(&walk.project, &researcher);
    served.save(FILE);
    served.marks_until(FILE, |marks| {
        marks
            .iter()
            .any(|mark| mark.message.contains("checked again"))
    });
    served.save(FILE);
    served.settle(Duration::from_millis(500));
    assert_eq!(researcher.researches(), 1);
    served.stop();
}
