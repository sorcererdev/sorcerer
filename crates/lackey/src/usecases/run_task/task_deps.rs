//! What a task runs with, and a running task's shared state: the follow loop and the helper
//! processes' requests (each on a thread of its own) meet here.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chrono::{DateTime, Utc};

use sorcerer_core::Cancel;
use sorcerer_core::domain::fences::Fences;
use sorcerer_core::ports::ledger::Ledger;
use sorcerer_models::ports::decider::Decider;

use crate::domain::config::LackeyConfig;
use crate::domain::log_text::title_of;
use crate::domain::seen_files::{Seen, SeenFiles, TextKey};
use crate::domain::status::CommandVerdict;
use crate::domain::task::{OpenQuestion, TaskFile, TaskRecord, TaskState};
use crate::domain::token_cost::{Prices, Spend, TokenUsage, UsageSeen};
use crate::ports::agent::Agent;
use crate::ports::clock::Clock;
use crate::ports::editor::Editor;
use crate::ports::journal::Journal;
use crate::ports::permission_store::PermissionStore;
use crate::ports::project_context::ProjectContext;
use crate::ports::task_store::TaskStore;

use super::showing::Shown;

/// Everything a task needs besides its order. Shared (each field is cheap to clone) because a
/// task's helper processes call in from threads of their own.
#[derive(Clone)]
pub struct TaskDeps {
    pub agent: Arc<dyn Agent>,
    pub editor: Arc<dyn Editor>,
    pub tasks: Arc<dyn TaskStore>,
    pub journal: Arc<dyn Journal>,
    pub permissions: Arc<dyn PermissionStore>,
    pub ledger: Arc<dyn Ledger>,
    pub clock: Arc<dyn Clock>,
    pub context: Arc<dyn ProjectContext>,
    /// What the agent may not read or write.
    pub fences: Fences,
    pub root: PathBuf,
    pub config: LackeyConfig,
    /// The models' prices, for the cap and for what a stopped task is charged. A model with no
    /// known price is counted at the dearest known one.
    pub prices: Prices,
    /// Whether the process with this id is known to have ended: a task whose record says
    /// `running` while the process that followed it has ended is not running. A process that
    /// cannot be looked up has not ended, as far as this says.
    pub process_ended: fn(u32) -> bool,
    /// Jev, which sorts a task's final text (R8), recording its calls under `place`; none
    /// without its key, and then the final text follows the rule without Jev.
    pub decider: Option<Arc<dyn Decider>>,
}

/// A task while it runs.
pub struct LiveTask {
    pub id: String,
    /// The instruction's first sentence, for the status line and the marks.
    pub title: String,
    record: Mutex<TaskRecord>,
    /// When this run started: the task's start for its first run, the answer's for a resumed
    /// one. The clock on the task's line and the ledger's seconds count from here.
    pub run_started: DateTime<Utc>,
    /// The seconds the task's earlier runs took (0 in its first run), so its clock counts
    /// them: a task that ran 4 minutes before it waited starts its second run at 4m00s.
    pub earlier_seconds: u64,
    /// The question this run answers, for a resumed run: if the agent ends before it takes the
    /// answer, the task waits on this question again.
    pub answering: Option<OpenQuestion>,
    /// Whether the agent spoke through a medium in this turn: if it did not, its final text is
    /// posted so nothing it said is lost.
    spoke: AtomicBool,
    /// What the agent told the person in this turn (its notifies and notes), in order: what
    /// its final text is weighed against.
    told: Mutex<Vec<String>>,
    /// The tokens the stream showed so far, call by call.
    used: Mutex<UsageSeen>,
    /// The person's verdict on each command asked about, until the stream shows the command:
    /// the stream may show it before the question or after the answer.
    verdicts: Mutex<Verdicts>,
    /// What the task's line says besides the record and the spend.
    pub(super) shown: Mutex<Shown>,
    /// The texts of each file the agent has seen whole: what it read whole in this run, and what
    /// it wrote in any run (kept on the record too, `written_texts`).
    seen: Mutex<SeenFiles>,
    /// The texts a refusal has handed over in this run, so the same text is not sent again with
    /// every refusal.
    texts_handed: Mutex<HashSet<(String, TextKey)>>,
    pub cancel: Cancel,
}

impl LiveTask {
    /// A task's first run, starting at the record's start.
    pub fn new(record: TaskRecord) -> LiveTask {
        let started = record.started;
        LiveTask::of_a_run(record, started, None)
    }

    /// A resumed run of the task, which answers `question` and starts at `run_started`: its
    /// clock goes on from the seconds its earlier runs took (`earlier_seconds`), the wait
    /// between them left out.
    pub fn answering(
        record: TaskRecord,
        question: OpenQuestion,
        run_started: DateTime<Utc>,
    ) -> LiveTask {
        LiveTask::of_a_run(record, run_started, Some(question))
    }

    fn of_a_run(
        record: TaskRecord,
        run_started: DateTime<Utc>,
        answering: Option<OpenQuestion>,
    ) -> LiveTask {
        LiveTask {
            answering,
            id: record.id.clone(),
            title: title_of(&record.instruction),
            shown: Mutex::new(Shown::starting_at(run_started)),
            run_started,
            earlier_seconds: record.seconds_run,
            seen: Mutex::new(SeenFiles::with_written(record.written_texts.clone())),
            record: Mutex::new(record),
            spoke: AtomicBool::new(false),
            told: Mutex::new(Vec::new()),
            used: Mutex::new(UsageSeen::default()),
            verdicts: Mutex::new(Verdicts::default()),
            texts_handed: Mutex::new(HashSet::new()),
            cancel: Cancel::default(),
        }
    }

    /// The task as it stands.
    pub fn record(&self) -> TaskRecord {
        lock(&self.record).clone()
    }

    /// Changes the record and gives the new one back.
    pub fn update(&self, change: impl FnOnce(&mut TaskRecord)) -> TaskRecord {
        let mut record = lock(&self.record);
        change(&mut record);
        record.clone()
    }

    /// Counts a file as changed by the task (once). The write is not saved yet, so the task no
    /// longer has every file settled, whatever the person did with them while it waited.
    pub fn changed_file(&self, path: &str, new: bool) {
        self.update(|record| {
            record.files_settled = None;
            if !record.files.iter().any(|file| file.path == path) {
                record.files.push(TaskFile {
                    path: path.to_string(),
                    new,
                });
            }
        });
    }

    /// A whole `Read` of the main agent's showed `text` (`path` relative to the root, with `/`).
    pub fn read_whole(&self, path: &str, text: &str) {
        lock(&self.seen).read_whole(path, text);
    }

    /// The agent's own write landed as `text`; the record keeps it for a resumed run.
    pub fn wrote(&self, path: &str, text: &str) {
        self.seen_changes(|seen| seen.wrote(path, text));
    }

    /// lackey changed the file from `before` to `after` with lines of its own (a question placed
    /// under the instruction): seen whole when `before` was.
    pub fn changed_by_lackey(&self, path: &str, before: &str, after: &str) {
        self.seen_changes(|seen| seen.changed_by_lackey(path, before, after));
    }

    /// claude compacted the conversation: nothing the agent read or wrote counts any more.
    pub fn forget_seen_files(&self) {
        self.seen_changes(SeenFiles::forget);
    }

    /// Whether the agent has seen all of the file as it holds `now`.
    pub fn has_seen_whole(&self, path: &str, now: &str) -> Seen {
        lock(&self.seen).seen(path, now)
    }

    /// Whether a refusal in this run has already handed over this text of the file; the first
    /// call for a text says no and remembers it.
    pub fn handed_before(&self, path: &str, text: &str) -> bool {
        !lock(&self.texts_handed).insert((path.to_string(), TextKey::of(text)))
    }

    /// The seen texts changed, and the record's written ones with them.
    fn seen_changes(&self, change: impl FnOnce(&mut SeenFiles)) {
        let mut seen = lock(&self.seen);
        change(&mut seen);
        let written = seen.written().clone();
        drop(seen);
        self.update(|record| record.written_texts = written);
    }

    /// One call's tokens, as the stream showed them.
    pub fn used(&self, message_id: &str, model: &str, usage: TokenUsage) {
        lock(&self.used).saw(message_id, model, usage);
    }

    /// What the calls seen so far cost; `None` when none was seen. A call on a model with no
    /// known price is counted at the dearest known one.
    pub fn cost_seen(&self, prices: &Prices) -> Option<Spend> {
        lock(&self.used).cost(prices)
    }

    /// What the task has spent over all its runs: the earlier runs' cost on its record and the
    /// calls this run's stream showed so far, counted high when an earlier run was or when one
    /// call's model has no known price.
    ///
    /// Example: earlier runs that cost $0.50 and one call this run on a model with no price,
    /// worth $0.30 at the dearest known price, have spent $0.80, counted high.
    pub fn spent_so_far(&self, prices: &Prices) -> Spend {
        let earlier = self.record();
        let seen = self.cost_seen(prices).unwrap_or_default();
        Spend {
            usd: earlier.cost_usd + seen.usd,
            pricing: earlier.pricing.and(seen.pricing),
        }
    }

    /// The person's verdict on a command, as the permission question stands.
    pub fn command_verdict(&self, command: &str, verdict: CommandVerdict) {
        lock(&self.verdicts).asked(command, verdict);
    }

    /// The verdict on a command the stream now shows, taken (each is shown once).
    pub fn take_command_verdict(&self, command: &str) -> Option<CommandVerdict> {
        lock(&self.verdicts).shown(command)
    }

    pub fn spoke(&self) {
        self.spoke.store(true, Ordering::SeqCst);
    }

    pub fn has_spoken(&self) -> bool {
        self.spoke.load(Ordering::SeqCst)
    }

    /// How long this run has gone on, in seconds, at `now`.
    pub fn run_seconds(&self, now: DateTime<Utc>) -> f64 {
        (now - self.run_started).num_milliseconds().max(0) as f64 / 1000.0
    }

    /// Keeps what the agent told the person.
    pub fn told(&self, text: &str) {
        lock(&self.told).push(text.to_string());
    }

    /// What the agent told the person so far, in order.
    pub fn told_so_far(&self) -> Vec<String> {
        lock(&self.told).clone()
    }

    /// Whether it is still running or asking.
    pub fn is_live(&self) -> bool {
        lock(&self.record).state.agent_runs()
    }

    pub fn set_state(&self, state: TaskState) -> TaskRecord {
        self.update(|record| record.state = state)
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The verdicts kept for the stream, and the commands the stream showed before their answer.
///
/// A verdict is kept only while the stream has yet to show its command. When the stream shows
/// the command first (claude often does, then asks), the answer that follows is not kept: kept,
/// it would be shown for the next run of the same command, before that one is asked about.
///
/// Example: the stream shows `ls`, then `ls` is denied: nothing is kept, so a later `ls` the
/// stream shows says what it does, not `denied: ls`.
#[derive(Default)]
struct Verdicts {
    kept: HashMap<String, CommandVerdict>,
    /// How many times each command was shown before its answer came.
    shown_unanswered: HashMap<String, usize>,
}

impl Verdicts {
    fn asked(&mut self, command: &str, verdict: CommandVerdict) {
        let answered = verdict != CommandVerdict::Waiting;
        if answered && self.answer_was_awaited(command) {
            self.kept.remove(command);
        } else {
            self.kept.insert(command.to_string(), verdict);
        }
    }

    fn shown(&mut self, command: &str) -> Option<CommandVerdict> {
        let verdict = self.kept.remove(command);
        if matches!(verdict, None | Some(CommandVerdict::Waiting)) {
            *self
                .shown_unanswered
                .entry(command.to_string())
                .or_default() += 1;
        }
        verdict
    }

    /// Whether the stream showed the command before this answer, which then settles it.
    fn answer_was_awaited(&mut self, command: &str) -> bool {
        let Some(count) = self.shown_unanswered.get_mut(command) else {
            return false;
        };
        *count -= 1;
        if *count == 0 {
            self.shown_unanswered.remove(command);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_after_the_stream_showed_the_command_is_not_kept_for_the_next_run() {
        let mut verdicts = Verdicts::default();
        assert_eq!(verdicts.shown("ls"), None);
        verdicts.asked("ls", CommandVerdict::Waiting);
        verdicts.asked("ls", CommandVerdict::Denied);
        // the next `ls`, shown before it is asked about, has no verdict yet
        assert_eq!(verdicts.shown("ls"), None);
    }

    #[test]
    fn an_answer_before_the_stream_shows_the_command_is_kept_once() {
        let mut verdicts = Verdicts::default();
        verdicts.asked("ls", CommandVerdict::Waiting);
        verdicts.asked("ls", CommandVerdict::Allowed);
        assert_eq!(verdicts.shown("ls"), Some(CommandVerdict::Allowed));
        assert_eq!(verdicts.shown("ls"), None);
    }

    #[test]
    fn a_command_shown_while_it_waits_says_so_and_its_answer_is_not_kept() {
        let mut verdicts = Verdicts::default();
        verdicts.asked("ls", CommandVerdict::Waiting);
        assert_eq!(verdicts.shown("ls"), Some(CommandVerdict::Waiting));
        verdicts.asked("ls", CommandVerdict::Allowed);
        assert_eq!(verdicts.shown("ls"), None);
    }
}
