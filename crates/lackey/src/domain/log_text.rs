//! The sentences lackey says about tasks: the offer, the done message, the mark on a
//! changed file, a task's line in `lackey log`, and the small formats they share.

use crate::domain::task::{TaskRecord, TaskState};
use crate::domain::token_cost::Pricing;

/// The most characters of the instruction a title keeps.
const TITLE_CHARACTERS: usize = 48;

/// Dollars with two decimals: `$0.84`.
pub fn usd(dollars: f64) -> String {
    format!("${dollars:.2}")
}

/// A duration as the done message says it: `9s`, `1m35s`.
pub fn seconds_text(seconds: f64) -> String {
    let whole = seconds.round().max(0.0) as u64;
    match whole / 60 {
        0 => format!("{whole}s"),
        minutes => format!("{minutes}m{:02}s", whole % 60),
    }
}

/// A task's title: the instruction's first sentence, without the comment marks in front of
/// it, its first letter lowered, cut at 48 characters with `…`. A sentence ends at `.`, `?` or
/// `!` followed by a space or the end, so `0.0` does not end one.
///
/// Example: `Cancelling less than two hours before the slot should be refused.` is
/// `cancelling less than two hours before the slot…`, and
/// `# Make average return 0.0 for an empty list.` is
/// `make average return 0.0 for an empty list`.
pub fn title_of(instruction: &str) -> String {
    let squashed = instruction.split_whitespace().collect::<Vec<_>>().join(" ");
    let first_sentence = first_sentence(without_comment_marks(&squashed));
    let lowered = lowered_first_letter(first_sentence);
    if lowered.chars().count() <= TITLE_CHARACTERS {
        return lowered;
    }
    let kept: String = lowered.chars().take(TITLE_CHARACTERS - 1).collect();
    format!("{}…", kept.trim_end())
}

/// The person's words without the comment marks around them and with their spaces squashed:
/// the heading of a reply's note.
///
/// Example: `    # why is the tax\n    # not in here?` is `why is the tax not in here?`.
pub fn asked_text(text: &str) -> String {
    let squashed = text
        .lines()
        .map(|line| without_comment_marks(line.trim()))
        .collect::<Vec<_>>()
        .join(" ");
    squashed.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The text after the punctuation a comment starts with (`#`, `//`, `--`, `/*`), and with the
/// marks that close one (`*/`, `-->`) taken off its end. Quotes, backticks and brackets stay:
/// they can start the instruction itself.
fn without_comment_marks(text: &str) -> &str {
    let is_mark = |c: char| c.is_ascii_punctuation() && !"`'\"([{<".contains(c);
    text.trim_start_matches(is_mark)
        .trim_end_matches(|c: char| c.is_ascii_punctuation() && "*/->".contains(c))
        .trim()
}

/// The first sentence, without its closing `.`, `?` or `!`.
fn first_sentence(text: &str) -> &str {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let end = chars
        .windows(2)
        .find(|pair| ".?!".contains(pair[0].1) && pair[1].1 == ' ')
        .map_or(text.len(), |pair| pair[1].0);
    text[..end]
        .trim_end()
        .trim_end_matches(['.', '?', '!'])
        .trim()
}

fn lowered_first_letter(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The code action that offers an instruction, with its estimate and model:
/// `lackey: do this · ~$0.50 · sonnet`; when the day's budget is spent,
/// `lackey: do this · budget spent`.
pub fn offer_title(estimate: Option<f64>, model: &str) -> String {
    match estimate {
        Some(dollars) => format!("lackey: do this · ~{} · {model}", usd(dollars)),
        None => "lackey: do this · budget spent".to_string(),
    }
}

/// The offer for an instruction Jev says carries a finished task on (R12):
/// `lackey: do this · continues "rename Order to Purchase"`.
pub fn continues_offer_title(title: &str) -> String {
    format!("lackey: do this · continues \u{201c}{title}\u{201d}")
}

/// The offer beside it, or alone when Jev could not say: `lackey: do this as a new task ·
/// ~$0.50 · sonnet`, and with no word from Jev, `… · continuing needs Jev`.
pub fn new_task_offer_title(price: &str, needs_jev: ContinuingNeedsJev) -> String {
    let offer = format!("lackey: do this as a new task · {price}");
    match needs_jev {
        ContinuingNeedsJev::No => offer,
        ContinuingNeedsJev::Yes => format!("{offer} · continuing needs Jev"),
    }
}

/// Whether an offer says that continuing the finished task needs Jev.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContinuingNeedsJev {
    No,
    Yes,
}

/// The offer on text Jev takes for the answer to an open question (design 2.6):
/// `lackey: send this as your answer to "Keep the old table name?"`.
pub fn send_as_answer_title(question: &str) -> String {
    format!("lackey: send this as your answer to \u{201c}{question}\u{201d}")
}

/// The mark on such text: it is offered, never sent unasked.
pub fn reads_as_answer_text(question: &str) -> String {
    format!("lackey: this reads as your answer to \u{201c}{question}\u{201d} · its action sends it")
}

/// How many files, said: `1 file`, `3 files`.
pub fn files_text(count: usize) -> String {
    match count {
        1 => "1 file".to_string(),
        n => format!("{n} files"),
    }
}

/// How many files, and how many of them the editor has not saved: `16 files, 14 not saved`;
/// when none is unsaved, just `16 files`.
fn files_and_unsaved_text(files: usize, not_saved: usize) -> String {
    match not_saved {
        0 => files_text(files),
        n => format!("{}, {n} not saved", files_text(files)),
    }
}

/// Dollars spent, with `(price unknown, counted high)` after them when a model had no known
/// price and its calls were counted at the dearest known one: `$0.40 (price unknown, counted
/// high)`.
pub fn spent_text(cost: f64, pricing: Pricing) -> String {
    match pricing {
        Pricing::Known => usd(cost),
        Pricing::UnknownCountedHigh => format!("{} ({})", usd(cost), counted_high_text()),
    }
}

/// What a spend counted at the dearest known price says after it.
pub fn counted_high_text() -> &'static str {
    "price unknown, counted high"
}

/// The message at the end of a task:
/// `lackey: done · refuse late cancellations · 4 files · $0.71 · 1m35s`. A task that
/// failed or was stopped says so in place of `done`. Files the editor holds changed but unsaved
/// are counted, since lackey never saves: `16 files, 14 not saved`.
pub fn done_text(task: &TaskRecord, seconds: f64, not_saved: usize) -> String {
    let word = match task.state {
        TaskState::Failed => "failed",
        TaskState::Stopped => "stopped",
        TaskState::Waiting => "paused with a question",
        _ => "done",
    };
    let mut parts = vec![
        format!("lackey: {word}"),
        title_of(&task.instruction),
        files_and_unsaved_text(task.files.len(), not_saved),
        spent_text(task.cost_usd, task.pricing),
        seconds_text(seconds),
    ];
    if let (TaskState::Failed, Some(note)) = (task.state, &task.note) {
        parts.push(note.clone());
    }
    parts.join(" · ")
}

/// The message when lackey stops a task at its cap:
/// `lackey: this task has spent its $2.00 · stopped · 11 files, 11 not saved`.
pub fn cap_spent_text(task: &TaskRecord, cap: f64, not_saved: usize) -> String {
    format!(
        "lackey: this task has spent its {} · stopped · {}",
        usd(cap),
        files_and_unsaved_text(task.files.len(), not_saved)
    )
}

/// The message when the session a task was to resume is gone.
pub fn session_gone_text() -> String {
    "lackey: that session is gone · your answer is offered as a new task".to_string()
}

/// The message when a task that was to carry an earlier one on got nothing from the agent,
/// with why (that the session is gone, or the first line the agent said on its way out;
/// nothing when it said nothing):
/// `lackey: the earlier task could not be continued (its session is gone) · nothing was spent ·
/// do this as a new task`.
pub fn not_continued_text(why: &str) -> String {
    let why = first_line_said(why);
    let in_words = if why.is_empty() {
        String::new()
    } else {
        format!(" ({why})")
    };
    format!(
        "lackey: the earlier task could not be continued{in_words} · nothing was spent · do this as a new task"
    )
}

/// The message when a resumed run ended before the agent took the answer, with what the agent
/// said on its way out (its first line; nothing when it said nothing):
/// `lackey: claude ended before it took your answer (Not logged in) · nothing was spent · the
/// task still waits; if its session is gone, write a new instruction`.
pub fn answer_not_taken_text(said: &str) -> String {
    let said = first_line_said(said);
    let in_its_words = if said.is_empty() {
        String::new()
    } else {
        format!(" ({said})")
    };
    format!(
        "lackey: claude ended before it took your answer{in_its_words} · nothing was spent · the task still waits; if its session is gone, write a new instruction"
    )
}

/// The first line that says something, at most 200 characters of it.
pub fn first_line_said(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .chars()
        .take(200)
        .collect()
}

/// The mark on the first changed line of a file a task changed, saying plainly what it is:
/// `✦ lackey changed this line in task "refuse late cancellations" · 3 files · $0.84`, or
/// `… · asked in another file · …` on a file other than the one the task was asked in.
pub fn task_mark_text(task: &TaskRecord, the_asked_file: bool) -> String {
    let which = if the_asked_file {
        files_text(task.files.len())
    } else {
        "asked in another file".to_string()
    };
    format!(
        "\u{2726} lackey changed this line in task \"{}\" · {which} · {}",
        title_of(&task.instruction),
        usd(task.cost_usd)
    )
}

/// One task in `lackey log`: `t3f9a01c2  done  2 files  $0.71  cancel_booking.py:31
/// refuse late cancellations`.
pub fn task_line(task: &TaskRecord) -> String {
    format!(
        "{}  {:<11}  {:<7}  {}  {}:{}  {}",
        task.id,
        state_word(task.state),
        files_text(task.files.len()),
        usd(task.cost_usd),
        task.file,
        task.line,
        title_of(&task.instruction)
    )
}

/// A state as a record names it.
pub fn state_word(state: TaskState) -> &'static str {
    match state {
        TaskState::Running => "running",
        TaskState::Asking => "asking",
        TaskState::Waiting => "waiting",
        TaskState::Done => "done",
        TaskState::Failed => "failed",
        TaskState::Stopped => "stopped",
        TaskState::Interrupted => "interrupted",
        TaskState::Undone => "undone",
        TaskState::Kept => "kept",
    }
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;

    use super::*;
    use crate::domain::task::TaskFile;

    fn task() -> TaskRecord {
        let mut task = TaskRecord::started(
            "t1",
            "Refuse late cancellations. Two hours before.",
            "src/cancel_booking.txt",
            31,
            DateTime::from_timestamp(0, 0).unwrap(),
        );
        task.files = ["a", "b", "c", "d"]
            .iter()
            .map(|path| TaskFile {
                path: path.to_string(),
                new: false,
            })
            .collect();
        task.cost_usd = 0.71;
        task.state = TaskState::Done;
        task
    }

    #[test]
    fn the_asked_text_drops_the_comment_marks_of_each_line() {
        assert_eq!(
            asked_text("    # why is the tax\n    # not in here?\n"),
            "why is the tax not in here?"
        );
        assert_eq!(asked_text("// Why? */"), "Why?");
    }

    #[test]
    fn the_done_message_names_the_title_files_cost_and_time() {
        assert_eq!(
            done_text(&task(), 95.0, 0),
            "lackey: done · refuse late cancellations · 4 files · $0.71 · 1m35s"
        );
    }

    #[test]
    fn the_done_message_counts_the_files_not_saved() {
        assert_eq!(
            done_text(&task(), 95.0, 3),
            "lackey: done · refuse late cancellations · 4 files, 3 not saved · $0.71 · 1m35s"
        );
    }

    #[test]
    fn a_title_is_the_first_sentence_lowered_and_cut() {
        assert_eq!(
            title_of("Refuse late cancellations."),
            "refuse late cancellations"
        );
        let long = title_of("Cancelling less than two hours before the slot should be refused.");
        assert_eq!(long, "cancelling less than two hours before the slot…");
    }

    #[test]
    fn a_title_drops_the_comment_mark_and_keeps_a_number_whole() {
        assert_eq!(
            title_of("# Make average return 0.0 for an empty list. Then test it."),
            "make average return 0.0 for an empty list"
        );
        assert_eq!(title_of("// Refuse late ones */"), "refuse late ones");
        assert_eq!(title_of("`total` should round?"), "`total` should round");
    }

    #[test]
    fn the_offer_names_its_estimate_or_the_spent_budget() {
        assert_eq!(
            offer_title(Some(0.5), "sonnet"),
            "lackey: do this · ~$0.50 · sonnet"
        );
        assert_eq!(
            offer_title(None, "sonnet"),
            "lackey: do this · budget spent"
        );
    }

    #[test]
    fn a_mark_names_the_task_and_whether_it_is_the_asked_file() {
        assert_eq!(
            task_mark_text(&task(), true),
            "✦ lackey changed this line in task \"refuse late cancellations\" · 4 files · $0.71"
        );
        assert!(task_mark_text(&task(), false).contains("· asked in another file ·"));
    }

    #[test]
    fn durations_are_seconds_then_minutes() {
        assert_eq!(seconds_text(9.4), "9s");
        assert_eq!(seconds_text(95.0), "1m35s");
    }
}
