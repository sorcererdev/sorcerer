//! What to do next on a root: one sentence for the editor's lens above the root's line, and what
//! the lens does when it is clicked. The server builds both, so the editors only draw the
//! sentence and do the action.
//!
//! ```text
//! Aggregate: 2 of 4 done · Persistence: 2 holes open
//! ```

use serde::Serialize;

use crate::domain::step_status::Enter;

/// What to do next: the sentence the lens shows, and what a click on it does.
///
/// Example: `{ text: "Aggregate: 1 of 4 done · next: Persistence", do: { form: … } }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NextStep {
    pub text: String,
    #[serde(rename = "do")]
    pub action: Enter,
}

/// Why the first step not done is not done yet, in the order the status tells it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NextWhy {
    /// None of the step's files is there.
    NotStarted,
    /// A file the step needs is not there: its path.
    Missing(String),
    /// The model changed since the tables the step laid out were approved.
    TablesStale,
    /// This many holes are open in the step's files.
    HolesOpen(usize),
    /// An item of the step's picks that is neither made nor left out.
    PickNew(String),
    /// The step's check has not run for the files as they are now, and may run.
    RunCheck,
    /// The step's check failed for the files as they are now, and may run again.
    CheckFailed,
    /// The step's check would run, but the project is not trusted.
    NotTrusted,
}

/// Where the first step not done is: its flow, its name and number, and how far the flow is.
///
/// Example: step 3 of the flow `Aggregate`, which has 4 steps with 2 done, is
/// `NextPlace { flow: "Aggregate", step: "Persistence", number: 3, total: 4, done: 2 }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NextPlace<'a> {
    pub flow: &'a str,
    pub step: &'a str,
    /// The step's place in its flow, from 1.
    pub number: usize,
    /// The steps in the flow.
    pub total: usize,
    /// The steps of the flow that are done.
    pub done: usize,
}

/// The sentence for the first step not done: the flow, how far it is, the step and why.
///
/// Example: `Aggregate: 2 of 4 done · Persistence: 1 hole open`; with no step done yet,
/// `Aggregate: step 1 of 4 · next: Domain model`.
pub fn next_text(place: &NextPlace, why: &NextWhy) -> String {
    let flow = place.flow;
    let lead = lead_text(place);
    let step = place.step;
    match why {
        NextWhy::NotStarted => format!("{flow}: {lead} · next: {step}"),
        NextWhy::Missing(path) => {
            let name = path.rsplit('/').next().unwrap_or(path);
            format!("{flow}: {lead} · {step}: missing {name}")
        }
        NextWhy::TablesStale => {
            format!("{flow}: {lead} · {step}: the model changed, run it again")
        }
        NextWhy::HolesOpen(1) => format!("{flow}: {lead} · {step}: 1 hole open"),
        NextWhy::HolesOpen(count) => format!("{flow}: {lead} · {step}: {count} holes open"),
        NextWhy::PickNew(name) => format!("{flow}: {lead} · {step}: {name} new"),
        NextWhy::RunCheck => format!("{flow}: {lead} · {step}: run the check"),
        NextWhy::CheckFailed => {
            format!("{flow}: {lead} · {step}: the check failed, run it again")
        }
        NextWhy::NotTrusted => {
            format!("{flow}: {lead} · {step}: run \"spellbook trust\" to check")
        }
    }
}

/// `step 3 of 4` while no step is done, else `2 of 4 done`.
fn lead_text(place: &NextPlace) -> String {
    match place.done {
        0 => format!("step {} of {}", place.number, place.total),
        done => format!("{done} of {} done", place.total),
    }
}

/// The sentence when every step of every flow is done: `Aggregate: done`, or with several flows
/// `Aggregate, Billing: done`.
pub fn all_done_next_text(flows: &[&str]) -> String {
    format!("{}: done", flows.join(", "))
}

/// The sentence while a check runs: `Aggregate: checking…`.
pub fn checking_text(flow: &str) -> String {
    format!("{flow}: checking…")
}

/// What a click says in a project that is not trusted, where nothing may run.
pub fn checks_not_trusted_text() -> String {
    "the checks run only in a trusted project: run \"spellbook trust\" in it".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(done: usize) -> NextPlace<'static> {
        NextPlace {
            flow: "Aggregate",
            step: "Persistence",
            number: 3,
            total: 4,
            done,
        }
    }

    #[test]
    fn the_lead_counts_steps_until_one_is_done() {
        let rows = [
            (NextWhy::NotStarted, "next: Persistence"),
            (
                NextWhy::Missing("src/a/b/repo.txt".into()),
                "Persistence: missing repo.txt",
            ),
            (
                NextWhy::TablesStale,
                "Persistence: the model changed, run it again",
            ),
            (NextWhy::HolesOpen(1), "Persistence: 1 hole open"),
            (NextWhy::HolesOpen(3), "Persistence: 3 holes open"),
            (NextWhy::PickNew("Set".into()), "Persistence: Set new"),
            (NextWhy::RunCheck, "Persistence: run the check"),
            (
                NextWhy::CheckFailed,
                "Persistence: the check failed, run it again",
            ),
            (
                NextWhy::NotTrusted,
                "Persistence: run \"spellbook trust\" to check",
            ),
        ];
        for (why, tail) in rows {
            assert_eq!(
                next_text(&place(0), &why),
                format!("Aggregate: step 3 of 4 · {tail}")
            );
            assert_eq!(
                next_text(&place(2), &why),
                format!("Aggregate: 2 of 4 done · {tail}")
            );
        }
    }

    #[test]
    fn done_and_checking_name_their_flows() {
        assert_eq!(all_done_next_text(&["Aggregate"]), "Aggregate: done");
        assert_eq!(
            all_done_next_text(&["Aggregate", "Billing"]),
            "Aggregate, Billing: done"
        );
        assert_eq!(checking_text("Aggregate"), "Aggregate: checking…");
    }
}
