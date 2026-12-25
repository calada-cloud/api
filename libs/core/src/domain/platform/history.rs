use jiff::{SignedDuration, Timestamp};

const SECONDS_IN_A_DAY: i64 = 24 * 60 * 60;
/// How long after midnight a value still tells what was used at midnight.
const STILL_TRUE: SignedDuration = SignedDuration::from_mins(5);
pub const DAYS_KEPT: i64 = 30;

/// 00:00 UTC
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Midnight(i64);

/// The memory that the services reserved at midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryRecord {
    pub at: Midnight,
    pub used_mib: i64,
}

impl Midnight {
    pub fn before(now: Timestamp) -> Self {
        Self(now.as_second().div_euclid(SECONDS_IN_A_DAY))
    }

    pub fn plus_days(self, days: i64) -> Self {
        Self(self.0 + days)
    }

    pub fn timestamp(self) -> Timestamp {
        Timestamp::from_second(self.0 * SECONDS_IN_A_DAY).unwrap_or(Timestamp::MAX)
    }
}

/// Knows which midnight comes next, so that the days that went by while the API was stopped are
/// never recorded.
#[derive(Debug, Clone, Copy)]
pub struct Schedule {
    next: Midnight,
}

impl Schedule {
    pub fn starting(now: Timestamp) -> Self {
        Self {
            next: Midnight::before(now).plus_days(1),
        }
    }

    /// The midnight to record now.
    pub fn due(&mut self, now: Timestamp) -> Option<Midnight> {
        let last = Midnight::before(now);
        if last < self.next {
            return None;
        }
        if now.duration_since(last.timestamp()) > STILL_TRUE {
            self.recorded(last);
            return None;
        }
        Some(last)
    }

    pub fn recorded(&mut self, midnight: Midnight) {
        self.next = midnight.plus_days(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(time: &str) -> Timestamp {
        time.parse().unwrap()
    }

    #[test]
    fn a_midnight_is_recorded_once_and_soon_after() {
        let mut schedule = Schedule::starting(at("2026-12-24T09:00:00Z"));
        assert_eq!(schedule.due(at("2026-12-24T23:59:59Z")), None);
        let due = schedule.due(at("2026-12-25T00:00:29Z")).unwrap();
        assert_eq!(due.timestamp(), at("2026-12-25T00:00:00Z"));
        assert_eq!(schedule.due(at("2026-12-25T00:04:59Z")), Some(due));
        schedule.recorded(due);
        assert_eq!(schedule.due(at("2026-12-25T00:05:00Z")), None);
        assert!(schedule.due(at("2026-12-26T00:00:00Z")).is_some());
    }

    #[test]
    fn a_midnight_that_was_missed_is_left_out() {
        let mut stopped = Schedule::starting(at("2026-12-25T00:00:01Z"));
        assert_eq!(stopped.due(at("2026-12-25T00:00:31Z")), None);

        let mut failing = Schedule::starting(at("2026-12-24T09:00:00Z"));
        assert!(failing.due(at("2026-12-25T00:04:00Z")).is_some());
        assert_eq!(failing.due(at("2026-12-25T00:05:01Z")), None);

        let mut asleep = Schedule::starting(at("2026-12-20T09:00:00Z"));
        assert_eq!(asleep.due(at("2026-12-25T07:00:00Z")), None);
        assert!(asleep.due(at("2026-12-26T00:00:10Z")).is_some());
    }
}
