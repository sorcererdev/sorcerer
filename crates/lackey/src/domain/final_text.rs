//! A task's last words: when a turn ends with text, Jev says whether it asks the person
//! something, tells them something new, or says nothing new (R8). A question and a report are
//! placed like any reply; nothing new is only journaled. Without Jev, the text is posted when
//! the turn used no medium, and kept on the instruction's line when it ends in `?`, so a
//! question is never lost without a model deciding anything.

use sorcerer_models::domain::decide::{Answer, Question, Shape, UnsureAnswer, Weighed};

/// The most of the final text Jev is shown, in characters, and the most of what the turn told
/// (its end, the latest). A long report and a turn of many notes would otherwise make one call
/// cost many times the sixth of a tenth of a cent the triage cap counts on.
const TEXT_SHOWN: usize = 2000;
const TOLD_SHOWN: usize = 2000;

/// What a task's final text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinalTextKind {
    /// It asks the person to answer or decide, or offers more work.
    Question,
    /// It tells the person something they have not been told.
    Report,
    /// It repeats what was already said, or signs off.
    Nothing,
}

impl FinalTextKind {
    pub fn word(self) -> &'static str {
        match self {
            FinalTextKind::Question => "question",
            FinalTextKind::Report => "report",
            FinalTextKind::Nothing => "nothing",
        }
    }
}

/// The question about a final text, with what the turn already told the person (its notifies
/// and notes, in order) as context: the first 2,000 characters of the text and the last 2,000
/// of what was told.
///
/// Example: `Done. Should I also rename the table?` after the notify `renamed 16 files` is
/// likely a question.
pub fn final_text_question(text: &str, told: &[String]) -> Question {
    let told = match told {
        [] => "nothing yet".to_string(),
        told => last_chars(&told.join("\n\n"), TOLD_SHOWN),
    };
    let text: String = text.chars().take(TEXT_SHOWN).collect();
    let kinds = [
        (
            FinalTextKind::Question,
            "it asks the person to answer or decide, or offers more work",
        ),
        (
            FinalTextKind::Report,
            "it tells the person something they have not been told",
        ),
        (
            FinalTextKind::Nothing,
            "it repeats what was already said, or signs off",
        ),
    ];
    Question {
        kind: "final_text".into(),
        instructions: "A coding assistant finished its turn with `text`. `told` is what it \
                       already told the person during the turn. What is `text`?"
            .into(),
        shape: Shape::Choice(
            kinds
                .iter()
                .map(|(kind, meaning)| (kind.word().to_string(), meaning.to_string()))
                .collect(),
        ),
        context: vec![("text".into(), text), ("told".into(), told)],
        unsure: UnsureAnswer::NotAllowed,
    }
}

/// The last `most` characters of a text, or all of it when it is shorter.
fn last_chars(text: &str, most: usize) -> String {
    let skipped = text.chars().count().saturating_sub(most);
    text.chars().skip(skipped).collect()
}

/// What Jev's answer makes of the final text: its most likely kind; `None` when Jev did not
/// answer.
pub fn final_text_kind_of(weighed: &Weighed) -> Option<FinalTextKind> {
    let likeliest = weighed
        .distribution
        .iter()
        .max_by(|x, y| x.1.total_cmp(&y.1))
        .map(|(word, _)| word.as_str());
    let chosen = match &weighed.answer {
        Answer::Chosen(word, _) => Some(word.as_str()),
        _ => None,
    };
    let word = likeliest.or(chosen)?;
    [
        FinalTextKind::Question,
        FinalTextKind::Report,
        FinalTextKind::Nothing,
    ]
    .into_iter()
    .find(|kind| kind.word() == word)
}

/// The rule without Jev: a final text whose last character is `?` asks something.
///
/// Example: `Renamed it. Rename the table too?` asks; `Renamed it.` does not.
pub fn ends_in_a_question(text: &str) -> bool {
    text.trim_end().ends_with('?')
}

#[cfg(test)]
mod tests {
    use sorcerer_models::domain::decide::Confidence;

    use super::*;

    #[test]
    fn jevs_likeliest_kind_is_the_final_texts_and_no_answer_is_none() {
        let weighed = Weighed {
            answer: Answer::Chosen("report".into(), Confidence::Known(0.4)),
            distribution: vec![
                ("report".into(), 0.4),
                ("question".into(), 0.5),
                ("nothing".into(), 0.1),
            ],
        };
        assert_eq!(final_text_kind_of(&weighed), Some(FinalTextKind::Question));
        let chosen = Weighed {
            answer: Answer::Chosen("nothing".into(), Confidence::Known(0.8)),
            distribution: Vec::new(),
        };
        assert_eq!(final_text_kind_of(&chosen), Some(FinalTextKind::Nothing));
        assert_eq!(final_text_kind_of(&Weighed::unsure()), None);
    }

    #[test]
    fn the_question_carries_the_text_and_what_the_turn_told() {
        let question = final_text_question("Rename the table too?", &["renamed 16 files".into()]);
        assert_eq!(question.kind, "final_text");
        assert_eq!(
            question.context,
            [
                ("text".to_string(), "Rename the table too?".to_string()),
                ("told".to_string(), "renamed 16 files".to_string()),
            ]
        );
        assert_eq!(final_text_question("x", &[]).context[1].1, "nothing yet");
        let long = final_text_question(&"a".repeat(5000), &["b".repeat(3000), "the end".into()]);
        assert_eq!(long.context[0].1.chars().count(), 2000);
        assert_eq!(long.context[1].1.chars().count(), 2000);
        assert!(long.context[1].1.ends_with("b\n\nthe end"));
        assert!(ends_in_a_question("Rename the table too?  \n"));
        assert!(!ends_in_a_question("Renamed it."));
    }
}
