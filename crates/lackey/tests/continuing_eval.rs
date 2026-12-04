//! The eval of the two questions about tasks (`corpus/lackey/continuing`): each case's question
//! built with the shipped wording, Jev's answer replayed from the corpus's `jev/` recordings and
//! read at its cut, then scored against the author's label.
//!
//! `LACKEY_RECORD=jev` (with `JEV_API_KEY`) asks the live Jev what has no recording and writes
//! it under `jev/`: run by hand, refused when `CI` is set. A case with no recording is counted
//! as not scored; no test calls a model.
mod support;

use std::path::{Path, PathBuf};

use lackey::domain::continuing::{
    ANSWERS_CUT, CONTINUES_CUT, WaitingQuestion, answers_question, continues_question,
};
use lackey::domain::region::{Region, RegionPlace};
use lackey::domain::task::TaskRecord;
use serde::Deserialize;
use sorcerer_core::Cancel;
use sorcerer_core::adapters::env::SystemEnv;
use sorcerer_core::domain::unit::Span;
use sorcerer_models::adapters::jev::Jev;
use sorcerer_models::adapters::recorded_decider::RecordedDecider;
use sorcerer_models::domain::decide::Question;
use sorcerer_models::ports::decider::Decider;
use support::TempProject;

/// How many cases must come out as labelled once the corpus is recorded; 0 until then.
const PASSING: usize = 0;

#[derive(Deserialize)]
struct CasesFile {
    case: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    id: String,
    question: String,
    #[serde(default)]
    earlier: String,
    #[serde(default)]
    earlier_said: Option<String>,
    #[serde(default)]
    earlier_line: u32,
    #[serde(default)]
    asked: String,
    #[serde(default)]
    asked_in: String,
    #[serde(default)]
    asked_line: u32,
    file: String,
    line: u32,
    text: String,
    label: String,
}

impl Case {
    /// The case's question and the cut its answer is read at.
    fn question(&self) -> (Question, f64) {
        let region = Region::new(
            &self.file,
            Span {
                start: self.line,
                end: self.line,
            },
            &format!("{}\n", self.text),
            RegionPlace::Comment,
            None,
        );
        match self.question.as_str() {
            "continues" => {
                let earlier = TaskRecord {
                    note: self.earlier_said.clone(),
                    ..TaskRecord::started(
                        "t1",
                        &self.earlier,
                        &self.file,
                        self.earlier_line,
                        "2026-12-04T10:00:00Z".parse().unwrap(),
                    )
                };
                (continues_question(&region, &earlier), CONTINUES_CUT)
            }
            "answers_open_question" => {
                let waiting = WaitingQuestion {
                    id: "q1".into(),
                    text: self.asked.clone(),
                    file: self.asked_in.clone(),
                    line: self.asked_line,
                };
                (answers_question(&region, &waiting), ANSWERS_CUT)
            }
            other => panic!("{}: no question {other}", self.id),
        }
    }
}

fn corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/lackey/continuing")
}

fn decider(corpus: &Path) -> RecordedDecider {
    let recorded = RecordedDecider::new(corpus.join("jev"));
    match std::env::var("LACKEY_RECORD").ok().as_deref() {
        None => recorded,
        Some("jev") => {
            assert!(
                std::env::var_os("CI").is_none(),
                "LACKEY_RECORD is refused when CI is set"
            );
            let project = TempProject::with(&[]).project();
            let jev = Jev::from_env(&project.config.decide, &SystemEnv, None).unwrap();
            recorded.recording_with(jev)
        }
        Some(other) => panic!("LACKEY_RECORD={other}: expected jev"),
    }
}

#[test]
fn the_continuing_corpus_scores_at_least_its_passing_score() {
    let corpus = corpus();
    let cases: CasesFile =
        toml::from_str(&std::fs::read_to_string(corpus.join("cases.toml")).unwrap()).unwrap();
    let decider = decider(&corpus);
    let (mut right, mut wrong, mut not_recorded) = (0, Vec::new(), 0);
    for case in &cases.case {
        let (question, cut) = case.question();
        let Ok(answers) = decider.ask(std::slice::from_ref(&question), &Cancel::default()) else {
            not_recorded += 1;
            continue;
        };
        let said_yes = answers[0].answer.p_yes().is_some_and(|p| p >= cut);
        if said_yes == (case.label == "yes") {
            right += 1;
        } else {
            wrong.push(case.id.as_str());
        }
    }
    println!(
        "continuing corpus: {right} right, {} wrong {wrong:?}, {not_recorded} not recorded of {}",
        wrong.len(),
        cases.case.len()
    );
    #[expect(
        clippy::absurd_extreme_comparisons,
        reason = "PASSING is 0 until the corpus is recorded"
    )]
    let passes = right >= PASSING;
    assert!(passes, "{right} right, below {PASSING}");
}
