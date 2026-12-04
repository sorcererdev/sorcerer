//! What a running task's line says about it: the agent's steps, what it does, how long it has
//! been quiet. The follow loop and the helper processes' requests (on threads of their own)
//! both change it, so it lives in the task, and every change shows the new line at once.

use chrono::{DateTime, Utc};
use serde_json::json;

use crate::domain::plan::{Step, StepState};
use crate::domain::status::{Standing, TaskProgress, activity_of};
use crate::domain::task::TaskState;

use super::task_deps::{LiveTask, TaskDeps, lock};

/// After this many seconds with nothing from the agent, the line says so.
const QUIET_AFTER_SECONDS: i64 = 30;

/// Once quiet, the line says it again this often, so its count stays true.
const QUIET_REPEATED_SECONDS: i64 = 10;

/// What a task's line is made of, besides what the record and the spend already say.
pub(super) struct Shown {
    steps: Vec<Step>,
    activity: String,
    /// A fact about the activity, shown in brackets after it (`212 lines`); gone with the
    /// activity.
    detail: Option<String>,
    last_news: DateTime<Utc>,
    quiet_said_at: Option<DateTime<Utc>>,
    waiting: Waiting,
}

impl Shown {
    pub(super) fn starting_at(started: DateTime<Utc>) -> Shown {
        Shown {
            steps: Vec::new(),
            activity: "starting".to_string(),
            detail: None,
            last_news: started,
            quiet_said_at: None,
            waiting: Waiting::No,
        }
    }
}

/// The task's line says what the agent does now.
pub(super) fn show_activity(live: &LiveTask, activity: &str, deps: &TaskDeps) {
    show_what_it_does(live, activity, Waiting::No, deps);
}

/// The task's line says a command waits for the person's yes.
pub(super) fn show_waiting_for_the_person(live: &LiveTask, activity: &str, deps: &TaskDeps) {
    show_what_it_does(live, activity, Waiting::ForPermission, deps);
}

/// The task's line says the agent waits for the answer to its question.
pub(super) fn show_waiting_for_the_answer(live: &LiveTask, deps: &TaskDeps) {
    show_what_it_does(live, "asking", Waiting::ForAnswer, deps);
}

/// What the task waits on the person for, if anything.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Waiting {
    No,
    ForPermission,
    ForAnswer,
}

fn show_what_it_does(live: &LiveTask, activity: &str, waiting: Waiting, deps: &TaskDeps) {
    {
        let mut shown = lock(&live.shown);
        shown.activity = activity.to_string();
        shown.waiting = waiting;
        shown.detail = None;
    }
    show_now(live, deps);
}

/// The task's line says a file is being written and how far the text has come. The agent's
/// full call for the file, when it arrives, replaces this with the plain `writing …`.
///
/// Example: a `Write` of `src/gen.py` with 42 whole lines so far shows `writing gen.py (42
/// lines)`; with none yet, `writing gen.py`.
pub(super) fn show_composing(
    live: &LiveTask,
    tool: &str,
    path: &str,
    lines: usize,
    deps: &TaskDeps,
) {
    let input = json!({ "path": path, "file_path": path });
    let activity = activity_of(tool, &input, None, &deps.root);
    {
        let mut shown = lock(&live.shown);
        shown.activity = activity;
        shown.detail = (lines > 0).then(|| lines_text(lines));
        shown.waiting = Waiting::No;
    }
    show_now(live, deps);
}

fn lines_text(lines: usize) -> String {
    match lines {
        1 => "1 line".to_string(),
        _ => format!("{lines} lines"),
    }
}

/// The agent's list of steps, as it stands now; the steps it ticked since the last list are
/// given back, in order, and the line shows the new count.
///
/// Example: a list with `a` done and `b` doing, after one with only `a` doing, gives back `a`.
pub(super) fn show_steps(live: &LiveTask, steps: Vec<Step>, deps: &TaskDeps) -> Vec<Step> {
    let ticked = {
        let mut shown = lock(&live.shown);
        let ticked = newly_done(&shown.steps, &steps);
        shown.steps = steps;
        ticked
    };
    show_now(live, deps);
    ticked
}

/// Something came from the agent: a spell of quiet ends, and the line says what it did before.
pub(super) fn heard_from_the_agent(live: &LiveTask, deps: &TaskDeps) {
    let was_quiet = {
        let mut shown = lock(&live.shown);
        shown.last_news = deps.clock.now();
        shown.quiet_said_at.take().is_some()
    };
    if was_quiet {
        show_now(live, deps);
    }
}

/// When nothing has come for 30 s the line says `no news for 40s`, and says it again every
/// 10 s. A task that waits for the person's answer or yes is not quiet: it is waited for.
pub(super) fn show_quiet_when_due(live: &LiveTask, deps: &TaskDeps) {
    let asking = if live.record().state == TaskState::Asking {
        Waiting::ForAnswer
    } else {
        Waiting::No
    };
    let due = lock(&live.shown).quiet_is_due(deps.clock.now(), asking);
    if due {
        show_now(live, deps);
    }
}

impl Shown {
    /// Whether the line is to say `no news` now: 30 s after the last news, then every 10 s,
    /// noting that it was said. Time spent waiting for the person (the answer to an ask, or a
    /// yes to a command) is not silence: the count starts again when the wait ends, so a yes
    /// given after a minute is not followed at once by `no news for 60s`.
    fn quiet_is_due(&mut self, now: DateTime<Utc>, asking: Waiting) -> bool {
        if self.waiting != Waiting::No || asking != Waiting::No {
            self.last_news = now;
            return false;
        }
        let silent = (now - self.last_news).num_seconds();
        let said_since = self.quiet_said_at.map(|said| (now - said).num_seconds());
        let due = silent >= QUIET_AFTER_SECONDS
            && said_since.is_none_or(|since| since >= QUIET_REPEATED_SECONDS);
        if due {
            self.quiet_said_at = Some(now);
        }
        due
    }
}

/// The line as it stands, sent to the editor while `shown` is held, so no other thread can
/// change it and show in between: the last line the editor gets is always the newest.
///
/// Example: the task's thread reads the line as `thinking`, then a helper's request sets it to
/// `waiting for you: ls` and shows it. Had the lock been let go before the send, the task's
/// thread could send `thinking` last, and the line would say the agent thinks while it waits
/// for the person.
fn show_now(live: &LiveTask, deps: &TaskDeps) {
    let shown = lock(&live.shown);
    deps.editor
        .progress(&live.id, &progress_of(live, &shown, deps));
}

fn progress_of(live: &LiveTask, shown: &Shown, deps: &TaskDeps) -> TaskProgress {
    let now = deps.clock.now();
    let record = live.record();
    let spent = live.spent_so_far(&deps.prices);
    TaskProgress {
        steps: shown.steps.clone(),
        files_written: record.files.len(),
        detail: shown.detail.clone(),
        spent_usd: spent.usd,
        pricing: spent.pricing,
        cap_usd: deps.config.budget_per_task,
        elapsed_seconds: (now - live.run_started).num_seconds().max(0) as u64,
        earlier_seconds: live.earlier_seconds,
        standing: standing_of(shown, now),
        ..TaskProgress::of(&live.title, &shown.activity)
    }
}

fn standing_of(shown: &Shown, now: DateTime<Utc>) -> Standing {
    if shown.quiet_said_at.is_some() {
        Standing::Quiet {
            seconds: (now - shown.last_news).num_seconds().max(0) as u64,
        }
    } else {
        match shown.waiting {
            Waiting::ForPermission => Standing::WaitingForPermission,
            Waiting::ForAnswer => Standing::WaitingForAnswer,
            Waiting::No => Standing::Working,
        }
    }
}

/// The steps done in `now` that were not done in `before`, by their text.
fn newly_done(before: &[Step], now: &[Step]) -> Vec<Step> {
    let was_done = |step: &Step| {
        before
            .iter()
            .any(|old| old.text == step.text && old.state == StepState::Done)
    };
    now.iter()
        .filter(|step| step.state == StepState::Done && !was_done(step))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(text: &str, state: StepState) -> Step {
        Step {
            text: text.into(),
            state,
        }
    }

    #[test]
    fn a_step_ticked_since_the_last_list_is_new_and_a_step_listed_again_is_not() {
        let before = [step("a", StepState::Doing), step("b", StepState::Waiting)];
        let now = [step("a", StepState::Done), step("b", StepState::Waiting)];
        assert_eq!(newly_done(&before, &now), [step("a", StepState::Done)]);
        assert!(newly_done(&now, &now).is_empty());
    }

    #[test]
    fn the_time_waited_for_the_person_is_not_silence() {
        let started = DateTime::<Utc>::UNIX_EPOCH;
        let at = |seconds| started + chrono::Duration::seconds(seconds);
        let mut shown = Shown::starting_at(started);
        // a command waits a minute for the person's yes: never quiet
        shown.waiting = Waiting::ForPermission;
        assert!(!shown.quiet_is_due(at(60), Waiting::No));
        // the yes came: the silence counts from the end of the wait
        shown.waiting = Waiting::No;
        assert!(!shown.quiet_is_due(at(61), Waiting::No));
        assert!(shown.quiet_is_due(at(90), Waiting::No));
        // an ask waited on two minutes is not silence either
        let mut asked = Shown::starting_at(started);
        assert!(!asked.quiet_is_due(at(120), Waiting::ForAnswer));
        assert!(!asked.quiet_is_due(at(121), Waiting::No));
        assert!(asked.quiet_is_due(at(150), Waiting::No));
    }
}
