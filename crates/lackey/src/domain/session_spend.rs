//! What one run of a task cost, when a task is several runs of one `claude` session.
//!
//! `claude` reports its cost at the end of a run (`total_cost_usd` in the `result` line), but
//! the figure is the whole session's so far, not the run's (measured: a resumed session
//! reported $0.00320, then $0.00403, then $0.00472). A run's own cost is how much that total
//! grew since the last report, less what lackey already counted in between for runs that ended
//! with no report (a stop, a cap stop, a crash).

use serde::{Deserialize, Serialize};

/// A cost as `claude` reports it at the end of a run.
///
/// It is the one place that says what the figure covers: if a later `claude` reports each run
/// by itself, this is what changes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CostReported {
    /// The session's total, every run of it so far, in dollars.
    WholeSession(f64),
}

/// Where a task's session stands in money, kept on its record between runs.
///
/// Example: a first run reports $0.0032 (`reported_total` $0.0032); the person stops the next
/// run, which the stream showed spending $0.0005 (`counted_since` $0.0005); the run after that
/// reports $0.0050, so it cost $0.0050 - $0.0032 - $0.0005 = $0.0013, and the three runs add up
/// to the session's $0.0050.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionSpend {
    /// The session's total at the last run that reported one, in dollars.
    pub reported_total: f64,
    /// What lackey has counted since then for runs that ended without a report, in dollars.
    pub counted_since: f64,
}

/// What one run cost, and the session's spend after it: the run's cost goes on the record and
/// in the ledger; the spend is kept for the next run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RunCost {
    pub cost: f64,
    pub spend: SessionSpend,
}

impl SessionSpend {
    /// A run that ended with `claude`'s report: it cost what the session's total grew by,
    /// less what was counted already, never below nothing.
    ///
    /// A total below the last one reported is not this session's count going on (a total
    /// never falls): the count began again, so the whole of it is the run's cost. Counting the
    /// difference there would count nothing, and the task would spend past its cap unseen.
    ///
    /// Example: after a report of $1.12, a report of $0.30 is a run of $0.30, not of $0.
    pub fn reported(self, reported: CostReported) -> RunCost {
        let CostReported::WholeSession(total) = reported;
        let counted_before = if total < self.reported_total {
            0.0
        } else {
            self.reported_total + self.counted_since
        };
        RunCost {
            cost: (total - counted_before).max(0.0),
            spend: SessionSpend {
                reported_total: total,
                counted_since: 0.0,
            },
        }
    }

    /// A run that ended with `claude`'s report, whose stream showed a model with no known price
    /// and so was counted high at `counted_high`: it costs the larger of the two, since claude
    /// may not know that model's price either. What it is charged above the report is kept as
    /// counted, so the next report does not count it again.
    ///
    /// Example: a first run counted high at $1.50 that reports $0.10 costs $1.50, and $1.40 is
    /// kept as counted; a next run that reports $0.30 then costs $0.30 - $0.10 - $1.40, which is
    /// nothing.
    pub fn reported_at_least(self, reported: CostReported, counted_high: f64) -> RunCost {
        let run = self.reported(reported);
        let above_the_report = (counted_high - run.cost).max(0.0);
        RunCost {
            cost: run.cost + above_the_report,
            spend: SessionSpend {
                counted_since: above_the_report,
                ..run.spend
            },
        }
    }

    /// A run that ended with no report, charged `estimate`; the next report includes it, so it
    /// is remembered and not counted twice.
    pub fn estimated(self, estimate: f64) -> RunCost {
        RunCost {
            cost: estimate,
            spend: SessionSpend {
                counted_since: self.counted_since + estimate,
                ..self
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-12
    }

    #[test]
    fn a_new_sessions_first_report_is_the_runs_cost() {
        let run = SessionSpend::default().reported(CostReported::WholeSession(0.71));
        assert!(close(run.cost, 0.71));
        assert!(close(run.spend.reported_total, 0.71));
    }

    #[test]
    fn a_later_report_counts_only_what_the_total_grew() {
        let first = SessionSpend::default().reported(CostReported::WholeSession(0.0032));
        let second = first.spend.reported(CostReported::WholeSession(0.0040));
        assert!(close(second.cost, 0.0008), "{second:?}");
        assert!(close(first.cost + second.cost, 0.0040));
    }

    #[test]
    fn a_run_with_no_report_is_not_counted_again_by_the_next_report() {
        let first = SessionSpend::default().reported(CostReported::WholeSession(0.0032));
        let stopped = first.spend.estimated(0.0005);
        let third = stopped.spend.reported(CostReported::WholeSession(0.0050));
        assert!(close(third.cost, 0.0013), "{third:?}");
        assert!(close(first.cost + stopped.cost + third.cost, 0.0050));
        assert_eq!(third.spend.counted_since, 0.0);
    }

    #[test]
    fn a_total_that_fell_is_a_count_begun_again_and_is_counted_whole() {
        let first = SessionSpend::default().reported(CostReported::WholeSession(1.12));
        let again = first.spend.reported(CostReported::WholeSession(0.30));
        assert!(close(again.cost, 0.30), "{again:?}");
        assert!(close(again.spend.reported_total, 0.30));
    }

    #[test]
    fn a_run_counted_high_above_its_report_costs_the_count_and_keeps_the_excess() {
        let first =
            SessionSpend::default().reported_at_least(CostReported::WholeSession(0.10), 1.50);
        assert!(close(first.cost, 1.50), "{first:?}");
        assert!(close(first.spend.counted_since, 1.40), "{first:?}");
        let next = first.spend.reported(CostReported::WholeSession(2.00));
        assert!(close(next.cost, 0.50), "{next:?}");
        let below =
            SessionSpend::default().reported_at_least(CostReported::WholeSession(0.80), 0.30);
        assert!(close(below.cost, 0.80), "{below:?}");
        assert_eq!(below.spend.counted_since, 0.0);
    }

    #[test]
    fn an_estimate_above_what_the_session_then_reports_costs_the_next_run_nothing() {
        let stopped = SessionSpend::default().estimated(0.30);
        let next = stopped.spend.reported(CostReported::WholeSession(0.25));
        assert_eq!(next.cost, 0.0);
    }
}
