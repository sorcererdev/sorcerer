//! The sentences lackey says about tasks: the offer, the done message, the mark on a
//! changed file, a task's line in `lackey log`, and the small formats they share.

use crate::domain::continuing::TaskOffer;
use crate::domain::region_record::RegionRecord;
use crate::domain::task::{TaskRecord, TaskState};
use crate::domain::token_cost::Pricing;
use crate::domain::triage::Triaged;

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
    let squashed = asked_text(instruction);
    let first_sentence = first_sentence(&squashed);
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

/// The text with its first letter lowered, unless its first word has a capital inside it
/// (`TODO`, `JSON`, `CancelBooking`), which lowering would spoil (`tODO`).
fn lowered_first_letter(text: &str) -> String {
    let first_word = text.split_whitespace().next().unwrap_or_default();
    if first_word.chars().skip(1).any(char::is_uppercase) {
        return text.to_string();
    }
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// What an offer costs: the estimate and the model a task would run on, or that the day's
/// budget is spent. `task_cap` is the most one task may spend.
#[derive(Debug, Clone, PartialEq)]
pub struct OfferPrice {
    pub estimate: Estimate,
    pub model: String,
    pub task_cap: f64,
}

impl OfferPrice {
    /// `~$0.50 · sonnet`, `budget spent`, or `price unknown`.
    pub fn text(&self) -> String {
        match self.estimate {
            Estimate::About(dollars) => format!("~{} · {}", usd(dollars), self.model),
            Estimate::BudgetSpent => "budget spent".to_string(),
            Estimate::Unknown => "price unknown".to_string(),
        }
    }
}

/// What lackey can say of an offer's price.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Estimate {
    About(f64),
    /// The day's budget is spent.
    BudgetSpent,
    /// The project's state could not be read, so there is no estimate.
    Unknown,
}

/// What the offer names the task by: the person's own words in quotes
/// (`“refuse cancellations less than two hours before…”`), or, for an empty body lackey
/// fills in by rule, `fill in total_in_cents`.
pub fn offer_subject(record: &RegionRecord) -> String {
    match (&record.region.unit, record.triaged.by_rule) {
        (Some(unit), true) => format!("fill in {unit}"),
        _ => format!("\u{201c}{}\u{201d}", quoted_words(record.words_to_quote())),
    }
}

/// The title of the words, or, for words that are only marks (`// ?`), the words without their
/// comment marks (`?`).
fn quoted_words(words: &str) -> String {
    let title = title_of(words);
    if !title.is_empty() {
        return title;
    }
    match asked_text(words) {
        asked if asked.is_empty() => words.trim().to_string(),
        asked => asked,
    }
}

/// The code action that offers an instruction, with its subject, estimate and model:
/// `lackey: do this: “refuse cancellations less than two hours before…” · ~$0.50 · sonnet`;
/// when the day's budget is spent, `… · budget spent`. Editors find the action by the
/// start `lackey: do this`.
pub fn offer_title(subject: &str, price: &OfferPrice) -> String {
    format!("lackey: do this: {subject} · {}", price.text())
}

/// The offer for an instruction Jev says carries a finished task on (R12):
/// `lackey: do this: “now the tests too” · continues “rename Order to Purchase”`.
pub fn continues_offer_title(subject: &str, continues: &str) -> String {
    format!("lackey: do this: {subject} · {}", continues_text(continues))
}

/// The offer beside it, or alone when Jev could not say: `lackey: do this as a new task:
/// “now the tests too” · ~$0.50 · sonnet`, and with no word from Jev, `… · continuing needs
/// Jev`.
pub fn new_task_offer_title(
    subject: &str,
    price: &OfferPrice,
    needs_jev: ContinuingNeedsJev,
) -> String {
    let offer = format!(
        "lackey: do this as a new task: {subject} · {}",
        price.text()
    );
    match needs_jev {
        ContinuingNeedsJev::No => offer,
        ContinuingNeedsJev::Yes => format!("{offer} · continuing needs Jev"),
    }
}

fn continues_text(title: &str) -> String {
    format!("continues \u{201c}{title}\u{201d}")
}

/// The first line of an offer's mark, which says what lackey would do:
/// `I can do this: “refuse cancellations less than two hours before…” · ~$0.50 · sonnet`;
/// for an instruction that carries a finished task on,
/// `… · continues “rename Order to Purchase”`; when Jev could not say whether it does,
/// `… · ~$0.50 · sonnet · continuing needs Jev`.
pub fn offer_mark_first_line(record: &RegionRecord, price: &OfferPrice) -> String {
    let subject = offer_subject(record);
    match record.task_offer() {
        TaskOffer::New => format!("I can do this: {subject} · {}", price.text()),
        TaskOffer::Continues { title, .. } => {
            format!("I can do this: {subject} · {}", continues_text(&title))
        }
        TaskOffer::NewSinceContinuingNeedsJev => format!(
            "I can do this: {subject} · {} · continuing needs Jev",
            price.text()
        ),
    }
}

/// An offer's whole mark, the words a float or a hover shows: the first line, what the person
/// wrote and where, what lackey would run, how Jev read it, and the keys.
///
/// Example, for a comment in `CancelBooking.handle` at line 31:
///
/// ```text
/// I can do this: “cancelling less than two hours before the slot…” · ~$0.50 · sonnet
/// You wrote, in CancelBooking.handle (src/cancel_booking.py:31):
///   Cancelling less than two hours before the slot should be refused.
/// I would run one Claude Code task with those words as its instruction: sonnet, about $0.50, stopped at $2.00. Its edits land in your buffers, unsaved.
/// Read as an instruction (Jev: 0.72 not the file's own content, 0.41 asked for now).
/// <leader>ma does it · <leader>mlx dismisses it · <leader>mll says what it was
/// ```
pub fn offer_mark_text(
    record: &RegionRecord,
    price: &OfferPrice,
    first_line: u32,
    keys_hint: &str,
) -> String {
    [
        offer_mark_first_line(record, price),
        offer_wrote_text(record, first_line),
        indented(&record.region.text),
        offer_would_run_text(record, price),
        offer_read_text(&record.triaged),
        keys_hint.to_string(),
    ]
    .join("\n")
}

/// The text as written, each line indented two spaces, so code with `<`, `>` or closing
/// lines survives.
fn indented(text: &str) -> String {
    text.trim_end()
        .lines()
        .map(|line| format!("  {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn offer_wrote_text(record: &RegionRecord, first_line: u32) -> String {
    let region = &record.region;
    match &region.unit {
        Some(unit) => format!("You wrote, in {unit} ({}:{first_line}):", region.file),
        None => format!("You wrote, at {}:{first_line}:", region.file),
    }
}

fn offer_would_run_text(record: &RegionRecord, price: &OfferPrice) -> String {
    let what = match record.task_offer() {
        TaskOffer::Continues { title, .. } => format!(
            "carry on the finished task \u{201c}{title}\u{201d} in its own session with those words as its next instruction"
        ),
        TaskOffer::New | TaskOffer::NewSinceContinuingNeedsJev => {
            "run one Claude Code task with those words as its instruction".to_string()
        }
    };
    match price.estimate {
        Estimate::About(dollars) => format!(
            "I would {what}: {}, about {}, stopped at {}. Its edits land in your buffers, unsaved.",
            price.model,
            usd(dollars),
            usd(price.task_cap)
        ),
        Estimate::BudgetSpent => {
            format!("I would {what}, but today's budget is spent, so nothing runs until it resets.")
        }
        Estimate::Unknown => format!("I would {what}. Its edits land in your buffers, unsaved."),
    }
}

fn offer_read_text(triaged: &Triaged) -> String {
    if triaged.by_rule {
        return "Read as an instruction because the body is empty (a rule, no Jev).".to_string();
    }
    let score = |p: Option<f64>| p.map_or("?".to_string(), |p| format!("{p:.2}"));
    format!(
        "Read as an instruction (Jev: {} not the file\u{2019}s own content, {} asked for now).",
        score(triaged.jev_kind.map(|(_, not_aside)| not_aside)),
        score(triaged.addressed)
    )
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
    format!("this reads as your answer to \u{201c}{question}\u{201d} · its action sends it")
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
        assert_eq!(title_of("# TODO: handle errors"), "TODO: handle errors");
        assert_eq!(title_of("`total` should round?"), "`total` should round");
    }

    fn price() -> OfferPrice {
        OfferPrice {
            estimate: Estimate::About(0.5),
            model: "sonnet".into(),
            task_cap: 2.0,
        }
    }

    fn offered(text: &str, unit: Option<&str>, by_rule: bool) -> RegionRecord {
        use crate::domain::region::{Region, RegionPlace};
        let region = Region::new(
            "notes/cancel.txt",
            sorcerer_core::domain::unit::Span { start: 31, end: 31 },
            text,
            RegionPlace::Comment,
            unit.map(str::to_string),
        );
        RegionRecord {
            region,
            triaged: Triaged {
                kind: Some(crate::domain::triage::Kind::Instruction),
                jev_kind: Some((crate::domain::triage::Kind::Instruction, 0.72)),
                addressed: Some(0.41),
                wants_now: None,
                needs_decision: None,
                by_rule,
                continues: None,
                answers: None,
            },
            reply: None,
            dismissed: false,
            at: DateTime::from_timestamp(0, 0).unwrap(),
            persons_words: None,
        }
    }

    #[test]
    fn the_offer_quotes_the_persons_words_and_names_its_price() {
        let record = offered(
            "Refuse cancellations less than two hours before the slot.",
            None,
            false,
        );
        let subject = offer_subject(&record);
        assert_eq!(
            offer_title(&subject, &price()),
            "lackey: do this: \u{201c}refuse cancellations less than two hours before…\u{201d} · ~$0.50 · sonnet"
        );
        let spent = OfferPrice {
            estimate: Estimate::BudgetSpent,
            ..price()
        };
        assert_eq!(
            offer_title("\u{201c}x\u{201d}", &spent),
            "lackey: do this: \u{201c}x\u{201d} · budget spent"
        );
        assert_eq!(
            new_task_offer_title("\u{201c}x\u{201d}", &price(), ContinuingNeedsJev::Yes),
            "lackey: do this as a new task: \u{201c}x\u{201d} · ~$0.50 · sonnet · continuing needs Jev"
        );
        assert_eq!(
            continues_offer_title(
                "\u{201c}now the tests too\u{201d}",
                "rename Order to Purchase"
            ),
            "lackey: do this: \u{201c}now the tests too\u{201d} · continues \u{201c}rename Order to Purchase\u{201d}"
        );
    }

    #[test]
    fn an_offer_quotes_the_new_lines_not_the_old_block() {
        let mut record = offered("Old sentence.\nNow add the refund.", None, false);
        record.persons_words = Some("Now add the refund.".into());
        assert_eq!(
            offer_mark_first_line(&record, &price()),
            "I can do this: \u{201c}now add the refund\u{201d} · ~$0.50 · sonnet"
        );
    }

    #[test]
    fn an_empty_body_is_filled_in_by_rule() {
        let record = offered("", Some("total_in_cents"), true);
        assert_eq!(
            offer_mark_first_line(&record, &price()),
            "I can do this: fill in total_in_cents · ~$0.50 · sonnet"
        );
        assert!(
            offer_mark_text(&record, &price(), 31, "keys").contains("because the body is empty")
        );
    }

    #[test]
    fn comment_marks_inside_a_quote_are_left_out() {
        assert_eq!(
            title_of("# add a refund\n# for late ones"),
            "add a refund for late ones"
        );
        assert_eq!(
            offer_mark_first_line(&offered("// ?", None, false), &price()),
            "I can do this: \u{201c}?\u{201d} · ~$0.50 · sonnet"
        );
    }

    #[test]
    fn the_float_shows_code_as_written_and_an_unknown_price_is_not_a_spent_budget() {
        let record = offered("fn f() -> Vec<u8> {\n    vec![]\n}", None, false);
        let unknown = OfferPrice {
            estimate: Estimate::Unknown,
            ..price()
        };
        let text = offer_mark_text(&record, &unknown, 1, "keys");
        assert!(
            text.contains("  fn f() -> Vec<u8> {\n      vec![]\n  }\n"),
            "{text}"
        );
        assert!(!text.contains("budget is spent"), "{text}");
        assert!(
            text.starts_with("I can do this: \u{201c}fn f() -> Vec<u8> {"),
            "{text}"
        );
    }

    #[test]
    fn the_float_says_what_lackey_would_run() {
        let record = offered(
            "Cancelling less than two hours before the slot should be refused.",
            Some("CancelBooking.handle"),
            false,
        );
        assert_eq!(
            offer_mark_text(&record, &price(), 31, "<leader>ma does it"),
            "I can do this: \u{201c}cancelling less than two hours before the slot…\u{201d} · ~$0.50 · sonnet\n\
             You wrote, in CancelBooking.handle (notes/cancel.txt:31):\n\
             \x20 Cancelling less than two hours before the slot should be refused.\n\
             I would run one Claude Code task with those words as its instruction: sonnet, about $0.50, stopped at $2.00. Its edits land in your buffers, unsaved.\n\
             Read as an instruction (Jev: 0.72 not the file\u{2019}s own content, 0.41 asked for now).\n\
             <leader>ma does it"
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
