//! Jev and the researcher, as doubles: Jev answers each question by its kind from a table, the
//! researcher gives one fixed reply and records nothing.

use std::sync::Mutex;

use chrono::Utc;
use sorcerer_core::Cancel;
use sorcerer_core::domain::errand::Errand;
use sorcerer_models::domain::decide::{Answer, Confidence, Question, Weighed};
use sorcerer_models::domain::research::{Research, Researched};
use sorcerer_models::ports::decider::Decider;
use sorcerer_models::ports::researcher::Researcher;

/// Answers `kind` with the chosen kind at its probability, `addressed` with its probability,
/// `placement` with how likely it finds `inline` when it was told one ([`StubJev::placing`]),
/// `continues` and `answers_open_question` with how likely it finds yes (0 unless told), and
/// every other question yes at 0.9 (the claim checker's guards included; a placement asked of a
/// stub that was told none is so not answered).
pub struct StubJev {
    pub kind: &'static str,
    pub kind_p: f64,
    pub addressed: f64,
    pub inline: Option<f64>,
    /// What it calls a task's final text (`question`, `report`, `nothing`), when told one.
    pub final_text: Option<&'static str>,
    /// How likely it finds that a new instruction continues the finished task.
    pub continues: f64,
    /// How likely it finds that text written elsewhere answers the open question.
    pub answers: f64,
    pub asked: Mutex<Vec<Question>>,
}

impl StubJev {
    pub fn saying(kind: &'static str, kind_p: f64, addressed: f64) -> StubJev {
        StubJev {
            kind,
            kind_p,
            addressed,
            inline: None,
            final_text: None,
            continues: 0.0,
            answers: 0.0,
            asked: Mutex::new(Vec::new()),
        }
    }

    /// The same stub, finding every new instruction continues the finished task this likely.
    pub fn continuing(self, continues: f64) -> StubJev {
        StubJev { continues, ..self }
    }

    /// The same stub, taking any text written elsewhere for the open question's answer this
    /// likely.
    pub fn taking_as_answer(self, answers: f64) -> StubJev {
        StubJev { answers, ..self }
    }

    /// The same stub, finding a reply `inline` this likely (`buffer` the rest).
    pub fn placing(self, inline: f64) -> StubJev {
        StubJev {
            inline: Some(inline),
            ..self
        }
    }

    /// The same stub, calling every task's final text this kind.
    pub fn sorting(self, kind: &'static str) -> StubJev {
        StubJev {
            final_text: Some(kind),
            ..self
        }
    }

    /// The questions of a kind it was asked, in order.
    pub fn asked_of_kind(&self, kind: &str) -> Vec<Question> {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .filter(|question| question.kind == kind)
            .cloned()
            .collect()
    }

    /// The placement questions it was asked, in order.
    pub fn placements_asked(&self) -> Vec<Question> {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .filter(|question| question.kind == "placement")
            .cloned()
            .collect()
    }
}

impl Decider for StubJev {
    fn ask(&self, questions: &[Question], _: &Cancel) -> sorcerer_models::Result<Vec<Weighed>> {
        self.asked.lock().unwrap().extend(questions.iter().cloned());
        Ok(questions
            .iter()
            .map(|question| match (question.kind.as_str(), self.inline) {
                ("placement", Some(inline)) => Weighed {
                    answer: Answer::Chosen("inline".into(), Confidence::Known(inline)),
                    distribution: vec![("inline".into(), inline), ("buffer".into(), 1.0 - inline)],
                },
                ("final_text", _) if self.final_text.is_some() => Weighed {
                    answer: Answer::Chosen(
                        self.final_text.unwrap_or_default().into(),
                        Confidence::Known(0.9),
                    ),
                    distribution: Vec::new(),
                },
                (kind, _) => Weighed {
                    answer: match kind {
                        "kind" => Answer::Chosen(self.kind.into(), Confidence::Known(self.kind_p)),
                        "addressed" => Answer::Yes(Confidence::Known(self.addressed)),
                        "continues" => Answer::Yes(Confidence::Known(self.continues)),
                        "answers_open_question" => Answer::Yes(Confidence::Known(self.answers)),
                        _ => Answer::Yes(Confidence::Known(0.9)),
                    },
                    distribution: Vec::new(),
                },
            })
            .collect())
    }
}

/// Gives the same reply to every research, at $0.02, after `delay`; the first `failures`
/// researches fail with `failure` instead.
pub struct StubResearcher {
    pub reply: String,
    pub prompts: Mutex<Vec<String>>,
    pub delay: std::time::Duration,
    pub failures: Mutex<u32>,
    pub failure: String,
}

impl StubResearcher {
    pub fn replying(reply: &str) -> StubResearcher {
        StubResearcher {
            reply: reply.into(),
            prompts: Mutex::new(Vec::new()),
            delay: std::time::Duration::ZERO,
            failures: Mutex::new(0),
            failure: String::new(),
        }
    }

    /// Takes `delay` over each research.
    pub fn taking(self, delay: std::time::Duration) -> StubResearcher {
        StubResearcher { delay, ..self }
    }

    /// Fails the first `times` researches with the reply error `why`.
    pub fn failing(self, times: u32, why: &str) -> StubResearcher {
        StubResearcher {
            failures: Mutex::new(times),
            failure: why.into(),
            ..self
        }
    }
}

impl Researcher for StubResearcher {
    fn research(&self, research: Research, _: &Cancel) -> sorcerer_models::Result<Researched> {
        self.prompts.lock().unwrap().push(research.prompt.clone());
        std::thread::sleep(self.delay);
        {
            let mut failures = self.failures.lock().unwrap();
            if *failures > 0 {
                *failures -= 1;
                return Err(sorcerer_models::Error::Reply {
                    provider: "claude".into(),
                    why: self.failure.clone(),
                });
            }
        }
        Ok(Researched {
            answer: self.reply.clone(),
            errand: Errand {
                at: Utc::now(),
                product: research.product,
                verb: research.verb,
                model: research.model,
                provider: "stub".into(),
                cost_usd: Some(0.02),
                input_tokens: 0,
                output_tokens: 0,
                seconds: 1.0,
                ok: true,
                note: None,
            },
            reads: Vec::new(),
        })
    }
}
