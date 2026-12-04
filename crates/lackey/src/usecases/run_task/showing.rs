//! What a running task's line says about it: the agent's steps, what it does, how long it has
//! been quiet. The follow loop and the helper processes' requests (on threads of their own)
//! both change it, so it lives in the task, and every change shows the new line at once.

use chrono::{DateTime, Utc};

use crate::domain::plan::{PlanProgress, Step, StepState};
use crate::domain::status::{Standing, TaskProgress};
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
    last_news: DateTime<Utc>,
    quiet_said_at: Option<DateTime<Utc>>,
    waiting_for_the_person: bool,
}

impl Shown {
    pub(super) fn starting_at(started: DateTime<Utc>) -> Shown {
        Shown {
            steps: Vec::new(),
            activity: "starting".to_string(),
            last_news: started,
            quiet_said_at: None,
            waiting_for_the_person: false,
        }
    }
}

/// The task's line says what the agent does now.
pub(super) fn show_activity(live: &LiveTask, activity: &str, deps: &TaskDeps) {
    show_what_it_does(live, activity, Waiting::No, deps);
}

/// The task's line says a command waits for the person's yes.
pub(super) fn show_waiting_for_the_person(live: &LiveTask, activity: &str, deps: &TaskDeps) {
    show_what_it_does(live, activity, Waiting::ForThePerson, deps);
}

/// Whether what the task does is waiting for the person.
enum Waiting {
    No,
    ForThePerson,
}

fn show_what_it_does(live: &LiveTask, activity: &str, waiting: Waiting, deps: &TaskDeps) {
    {
        let mut shown = lock(&live.shown);
        shown.activity = activity.to_string();
        shown.waiting_for_the_person = matches!(waiting, Waiting::ForThePerson);
    }
    show_now(live, deps);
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
    let now = deps.clock.now();
    let due = {
        let mut shown = lock(&live.shown);
        let silent = (now - shown.last_news).num_seconds();
        let said_since = shown.quiet_said_at.map(|said| (now - said).num_seconds());
        let waited_for = shown.waiting_for_the_person || live.record().state == TaskState::Asking;
        let due = silent >= QUIET_AFTER_SECONDS
            && !waited_for
            && said_since.is_none_or(|since| since >= QUIET_REPEATED_SECONDS);
        if due {
            shown.quiet_said_at = Some(now);
        }
        due
    };
    if due {
        show_now(live, deps);
    }
}

fn show_now(live: &LiveTask, deps: &TaskDeps) {
    deps.editor.progress(&live.id, &progress_of(live, deps));
}

fn progress_of(live: &LiveTask, deps: &TaskDeps) -> TaskProgress {
    let now = deps.clock.now();
    let record = live.record();
    let shown = lock(&live.shown);
    TaskProgress {
        plan: (!shown.steps.is_empty()).then(|| PlanProgress::of(&shown.steps)),
        files_written: record.files.len(),
        spent_usd: live.cost_seen(deps.price_of).unwrap_or(0.0),
        cap_usd: deps.config.budget_per_task,
        elapsed_seconds: (now - record.started).num_seconds().max(0) as u64,
        standing: standing_of(&shown, now),
        ..TaskProgress::of(&live.title, &shown.activity)
    }
}

fn standing_of(shown: &Shown, now: DateTime<Utc>) -> Standing {
    if shown.quiet_said_at.is_some() {
        Standing::Quiet {
            seconds: (now - shown.last_news).num_seconds().max(0) as u64,
        }
    } else if shown.waiting_for_the_person {
        Standing::WaitingForPermission
    } else {
        Standing::Working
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
}
