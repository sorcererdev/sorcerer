//! The placement eval: every case of `corpus/lackey/placement` asked through the placement
//! question, and every final text through `final_text_kind`, with Jev's answers replayed from
//! the corpus's `jev/` recordings, then scored against `corpus.toml`'s passing scores: how many
//! replies land where their label says, how many final texts are sorted as labelled. A case
//! with no recording is counted as not recorded and scores nothing; it costs nothing and runs
//! in CI.
//!
//! `LACKEY_RECORD=jev` (with `JEV_API_KEY`) asks the live Jev the questions that have no
//! recording and writes them under `jev/`: a paid call, a fraction of a cent for the corpus,
//! run by hand and refused when `CI` is set. `LACKEY_EVAL_VERBOSE=1` prints every case.
use std::path::{Path, PathBuf};

use lackey::domain::final_text::{final_text_kind_of, final_text_question};
use lackey::domain::placement::{
    AskedIn, INLINE_CUT, InlineFit, Placement, QuestionOptions, ReplyKind, ReplyToPlace,
    inline_likelihood, placement_of, placement_question,
};
use serde::Deserialize;
use sorcerer_core::Cancel;
use sorcerer_core::adapters::env::SystemEnv;
use sorcerer_core::domain::config::DecideConfig;
use sorcerer_models::adapters::jev::Jev;
use sorcerer_models::adapters::recorded_decider::RecordedDecider;
use sorcerer_models::domain::decide::{Question, Weighed};
use sorcerer_models::ports::decider::Decider;

#[derive(Deserialize)]
struct CasesFile {
    case: Vec<Case>,
    final_text: Vec<FinalText>,
}

#[derive(Deserialize)]
struct Case {
    id: String,
    kind: String,
    asked: String,
    reply: String,
    #[serde(default)]
    options: Option<Vec<String>>,
    #[serde(default)]
    default: Option<String>,
    asked_in: String,
    around: String,
    label: String,
}

#[derive(Deserialize)]
struct FinalText {
    id: String,
    text: String,
    told: Vec<String>,
    label: String,
}

#[derive(Deserialize)]
struct CorpusFile {
    passing_scores: PassingScores,
}

#[derive(Deserialize)]
struct PassingScores {
    /// The fewest recorded placement cases that must land where their label says.
    placed_right_min: usize,
    /// The fewest recorded final texts that must be sorted as their label says.
    sorted_right_min: usize,
}

/// What one case came to: what code made of Jev's answer (`None`: not recorded), and Jev's
/// own number when there is one.
struct Outcome {
    id: String,
    label: String,
    got: Option<String>,
    jev: Option<f64>,
}

#[test]
fn the_placement_corpus_reaches_its_passing_scores() {
    let corpus = corpus_dir();
    let cases: CasesFile = read_toml(&corpus.join("cases.toml"));
    let scores: CorpusFile = read_toml(&corpus.join("corpus.toml"));
    let jev = recorded_decider(&corpus);
    let placed: Vec<Outcome> = cases.case.iter().map(|case| placed(case, &jev)).collect();
    let sorted: Vec<Outcome> = cases
        .final_text
        .iter()
        .map(|text| sorted(text, &jev))
        .collect();
    print_table("placement", &placed);
    print_table("final text", &sorted);
    assert!(
        right(&placed) >= scores.passing_scores.placed_right_min,
        "{} placed right, fewer than {}",
        right(&placed),
        scores.passing_scores.placed_right_min
    );
    assert!(
        right(&sorted) >= scores.passing_scores.sorted_right_min,
        "{} sorted right, fewer than {}",
        right(&sorted),
        scores.passing_scores.sorted_right_min
    );
}

fn corpus_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../corpus/lackey/placement")
}

fn read_toml<T: serde::de::DeserializeOwned>(path: &Path) -> T {
    toml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// One placement case asked and decided at the shipped cut, as the server would (every reply
/// in the corpus fits inline).
fn placed(case: &Case, jev: &RecordedDecider) -> Outcome {
    let reply = ReplyToPlace {
        asked: case.asked.clone(),
        reply: case.reply.clone(),
        kind: reply_kind(&case.kind),
        options: case.options.clone().map(|options| QuestionOptions {
            options,
            default: case.default.clone(),
        }),
        asked_in: asked_in(&case.asked_in),
        around: case.around.clone(),
    };
    let weighed = answered(jev, placement_question(&reply));
    Outcome {
        id: case.id.clone(),
        label: case.label.clone(),
        got: weighed
            .as_ref()
            .and_then(|weighed| placement_of(weighed, InlineFit::Fits))
            .map(|placement| {
                match placement {
                    Placement::Inline => "inline",
                    Placement::NewBuffer => "buffer",
                }
                .to_string()
            }),
        jev: weighed.as_ref().and_then(inline_likelihood),
    }
}

/// One final text sorted.
fn sorted(text: &FinalText, jev: &RecordedDecider) -> Outcome {
    let weighed = answered(jev, final_text_question(&text.text, &text.told));
    Outcome {
        id: text.id.clone(),
        label: text.label.clone(),
        got: weighed
            .as_ref()
            .and_then(final_text_kind_of)
            .map(|kind| kind.word().to_string()),
        jev: None,
    }
}

/// Jev's recorded answer to one question; `None` when it is not recorded.
fn answered(jev: &RecordedDecider, question: Question) -> Option<Weighed> {
    jev.ask(&[question], &Cancel::default())
        .ok()
        .and_then(|answers| answers.into_iter().next())
}

fn reply_kind(word: &str) -> ReplyKind {
    match word {
        "answer" => ReplyKind::Answer,
        "report" => ReplyKind::Report,
        "question" => ReplyKind::Question,
        other => panic!("kind {other}: expected answer, report or question"),
    }
}

fn asked_in(word: &str) -> AskedIn {
    match word {
        "comment" => AskedIn::CodeComment,
        "docstring" => AskedIn::Docstring,
        "prose" => AskedIn::Prose,
        "note" => AskedIn::Note,
        "empty-section" => AskedIn::EmptySection,
        other => {
            panic!("asked_in {other}: expected comment, docstring, prose, note or empty-section")
        }
    }
}

/// The corpus's recordings; under `LACKEY_RECORD=jev`, the live Jev answers what is not
/// recorded.
fn recorded_decider(corpus: &Path) -> RecordedDecider {
    let recorded = RecordedDecider::new(corpus.join("jev"));
    match std::env::var("LACKEY_RECORD").ok().as_deref() {
        None => recorded,
        Some("jev") => {
            assert!(
                std::env::var_os("CI").is_none(),
                "LACKEY_RECORD is refused when CI is set"
            );
            let jev = Jev::from_env(&DecideConfig::default(), &SystemEnv, None).unwrap();
            recorded.recording_with(jev)
        }
        Some(other) => panic!("LACKEY_RECORD={other}: expected jev"),
    }
}

fn right(outcomes: &[Outcome]) -> usize {
    outcomes
        .iter()
        .filter(|outcome| outcome.got.as_deref() == Some(outcome.label.as_str()))
        .count()
}

fn print_table(name: &str, outcomes: &[Outcome]) {
    let verbose = std::env::var_os("LACKEY_EVAL_VERBOSE").is_some();
    let recorded = outcomes.iter().filter(|o| o.got.is_some()).count();
    println!(
        "# {name}: {} of {recorded} recorded right ({} cases; inline cut {INLINE_CUT})",
        right(outcomes),
        outcomes.len()
    );
    for outcome in outcomes {
        let got = outcome.got.as_deref().unwrap_or("(not recorded)");
        if verbose
            || outcome
                .got
                .as_deref()
                .is_some_and(|got| got != outcome.label)
        {
            let jev = outcome
                .jev
                .map(|p| format!(" (inline {p:.2})"))
                .unwrap_or_default();
            println!("  {:4} {:8} -> {got}{jev}", outcome.id, outcome.label);
        }
    }
}
