//! What an offer costs before a task runs: the estimate (the median of the project's finished
//! tasks after five, else the start) and the model, or that the day's budget is spent.

use sorcerer_core::ports::ledger::Ledger;

use crate::domain::budget::{day_allows, spent_today};
use crate::domain::config::LackeyConfig;
use crate::domain::estimate::estimate_usd;
use crate::domain::log_text::{Estimate, OfferPrice};
use crate::domain::task::TaskState;
use crate::ports::clock::Clock;
use crate::ports::task_store::TaskStore;

/// The offer's price: `~$0.50 · sonnet`, or `budget spent`.
pub fn offer_price(
    tasks: &dyn TaskStore,
    ledger: &dyn Ledger,
    clock: &dyn Clock,
    config: &LackeyConfig,
) -> OfferPrice {
    let price = |estimate: Estimate| OfferPrice {
        estimate,
        model: config.model.clone(),
        task_cap: config.budget_per_task,
    };
    if !has_budget_to_offer(ledger, clock, config) {
        return price(Estimate::BudgetSpent);
    }
    let finished: Vec<f64> = tasks
        .read()
        .map(|rows| rows.tasks)
        .unwrap_or_default()
        .iter()
        .filter(|task| matches!(task.state, TaskState::Done | TaskState::Kept))
        .map(|task| task.cost_usd)
        .collect();
    price(Estimate::About(estimate_usd(
        &finished,
        config.estimate_start,
    )))
}

fn has_budget_to_offer(ledger: &dyn Ledger, clock: &dyn Clock, config: &LackeyConfig) -> bool {
    let errands = ledger.read().map(|rows| rows.errands).unwrap_or_default();
    day_allows(spent_today(&errands, clock.now(), clock.offset()), config)
}
