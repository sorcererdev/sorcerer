//! A clock that stands still, and one a test moves forward.

use std::sync::Mutex;

use chrono::{DateTime, Duration, FixedOffset, Utc};
use lackey::ports::clock::Clock;

pub struct FixedClock(pub DateTime<Utc>);

impl FixedClock {
    /// 26 November 2026, 20:00 UTC.
    pub fn thanksgiving() -> FixedClock {
        FixedClock("2026-11-26T20:00:00Z".parse().unwrap())
    }
}

impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        self.0
    }

    fn offset(&self) -> FixedOffset {
        FixedOffset::east_opt(0).unwrap()
    }
}

/// A clock that stands still until a test moves it.
pub struct MovableClock(Mutex<DateTime<Utc>>);

impl MovableClock {
    /// Starts at the same time as [`FixedClock::thanksgiving`].
    pub fn thanksgiving() -> MovableClock {
        MovableClock(Mutex::new(FixedClock::thanksgiving().0))
    }

    /// Moves the clock forward.
    pub fn advance(&self, seconds: i64) {
        *self.0.lock().unwrap() += Duration::seconds(seconds);
    }
}

impl Clock for MovableClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap()
    }

    fn offset(&self) -> FixedOffset {
        FixedOffset::east_opt(0).unwrap()
    }
}
