//! The built-in `timestamp`: a UTC time to the second, written `YYYYMMDDHHMMSS`, the way
//! migration tools name their files. spellbook issues one to each generation, and never the same
//! one twice in a project, so two generations run in the same second still sort in the order
//! they ran.

use chrono::{DateTime, NaiveDateTime, TimeDelta, Timelike, Utc};

/// How a timestamp is written: `20261128185718` is 2026-11-28 18:57:18 UTC.
const WRITTEN: &str = "%Y%m%d%H%M%S";

/// A time to the second, as the `timestamp` input carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Timestamp(DateTime<Utc>);

impl Timestamp {
    /// The clock's time, its fraction of a second dropped.
    ///
    /// Example: 18:57:18.6 is the timestamp `…185718`.
    pub fn at(time: DateTime<Utc>) -> Timestamp {
        Timestamp(time.with_nanosecond(0).unwrap_or(time))
    }

    /// The timestamp written as `YYYYMMDDHHMMSS`; `None` for any other text.
    ///
    /// Example: `"20261128185718"` reads; `"2026-11-28"` and `"tomorrow"` do not.
    pub fn parse(text: &str) -> Option<Timestamp> {
        NaiveDateTime::parse_from_str(text.trim(), WRITTEN)
            .ok()
            .map(|time| Timestamp(time.and_utc()))
    }

    /// The timestamp to give the next generation: the clock's time, or one second past the last
    /// one given when the clock has not moved past it. So timestamps only ever go up in a
    /// project, even when several generations run in one second or the clock steps back.
    ///
    /// Example: the last one given was `20261128185718`. At 18:57:18.6 the next is
    /// `20261128185719`; at 18:57:25 it is `20261128185725`.
    pub fn next(last: Option<Timestamp>, now: DateTime<Utc>) -> Timestamp {
        let now = Timestamp::at(now);
        match last {
            Some(last) if now <= last => Timestamp(last.0 + TimeDelta::seconds(1)),
            _ => now,
        }
    }

    /// The timestamp as a template reads it: `20261128185718`.
    pub fn text(&self) -> String {
        self.0.format(WRITTEN).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(hour: u32, minute: u32, second: u32, millis: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 28, hour, minute, second)
            .unwrap()
            + TimeDelta::milliseconds(i64::from(millis))
    }

    #[test]
    fn the_first_is_the_clocks_second() {
        assert_eq!(
            Timestamp::next(None, at(18, 57, 18, 600)).text(),
            "20261128185718"
        );
    }

    #[test]
    fn a_second_one_in_the_same_second_is_one_second_later() {
        let first = Timestamp::next(None, at(18, 57, 18, 100));
        let second = Timestamp::next(Some(first), at(18, 57, 18, 900));
        let third = Timestamp::next(Some(second), at(18, 57, 18, 950));
        assert_eq!(
            [first.text(), second.text(), third.text()],
            ["20261128185718", "20261128185719", "20261128185720"]
        );
    }

    #[test]
    fn once_the_clock_is_past_the_last_it_is_the_clock_again() {
        let last = Timestamp::parse("20261128185719").unwrap();
        assert_eq!(
            Timestamp::next(Some(last), at(18, 57, 25, 0)).text(),
            "20261128185725"
        );
    }

    #[test]
    fn a_clock_that_stepped_back_still_goes_up() {
        let last = Timestamp::parse("20261128190000").unwrap();
        assert_eq!(
            Timestamp::next(Some(last), at(18, 0, 0, 0)).text(),
            "20261128190001"
        );
    }

    #[test]
    fn only_the_written_form_reads() {
        assert!(Timestamp::parse("20261128185718").is_some());
        assert!(Timestamp::parse("2026-11-28").is_none());
        assert!(Timestamp::parse("tomorrow").is_none());
    }
}
