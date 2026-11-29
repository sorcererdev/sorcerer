//! The plans made and not applied yet, kept ten minutes, each with the versions of the open
//! documents it was planned against.

use std::collections::HashMap;

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Utc};

use crate::domain::plan::Plan;

/// How long a plan waits for its apply.
const KEPT: i64 = 10;

/// A plan waiting for its apply, and the version of each open document it was planned against,
/// by its path in the plan: a fix's document (the version the editor gave), or every open file a
/// sync or a generation reads (the versions the editor last reported). The edit that lands the plan carries
/// them, so the editor refuses a buffer that moved on.
pub(super) struct KeptPlan {
    pub(super) plan: Plan,
    pub(super) versions: BTreeMap<String, i32>,
}

/// Plans by id, with when each was made.
#[derive(Default)]
pub(super) struct PlanCache {
    made: HashMap<String, (DateTime<Utc>, KeptPlan)>,
}

impl PlanCache {
    /// Keeps a plan from `now`; plans older than ten minutes are dropped.
    pub(super) fn keep(&mut self, kept: KeptPlan, now: DateTime<Utc>) {
        self.drop_expired(now);
        self.made.insert(kept.plan.id.clone(), (now, kept));
    }

    /// Takes the plan out: a plan is applied once. `None` for an unknown or expired id.
    pub(super) fn take(&mut self, id: &str, now: DateTime<Utc>) -> Option<KeptPlan> {
        self.drop_expired(now);
        self.made.remove(id).map(|(_, kept)| kept)
    }

    fn drop_expired(&mut self, now: DateTime<Utc>) {
        let oldest = now - Duration::minutes(KEPT);
        self.made.retain(|_, (made, _)| *made > oldest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(id: &str) -> KeptPlan {
        KeptPlan {
            versions: BTreeMap::new(),
            plan: Plan {
                id: id.into(),
                generator: "g".into(),
                inputs: BTreeMap::new(),
                files: Vec::new(),
                holes: Vec::new(),
                fix: None,
                notes: Vec::new(),
                issued_timestamp: None,
            },
        }
    }

    fn at(time: &str) -> DateTime<Utc> {
        time.parse().unwrap()
    }

    #[test]
    fn a_plan_is_kept_for_ten_minutes() {
        let mut cache = PlanCache::default();
        cache.keep(plan("aaaa1111"), at("2026-11-22T12:00:00Z"));
        assert!(cache.take("aaaa1111", at("2026-11-22T12:09:59Z")).is_some());
        cache.keep(plan("bbbb2222"), at("2026-11-22T12:00:00Z"));
        assert!(cache.take("bbbb2222", at("2026-11-22T12:10:01Z")).is_none());
    }

    #[test]
    fn a_plan_is_taken_once() {
        let mut cache = PlanCache::default();
        cache.keep(plan("aaaa1111"), at("2026-11-22T12:00:00Z"));
        assert!(cache.take("aaaa1111", at("2026-11-22T12:01:00Z")).is_some());
        assert!(cache.take("aaaa1111", at("2026-11-22T12:01:00Z")).is_none());
    }
}
