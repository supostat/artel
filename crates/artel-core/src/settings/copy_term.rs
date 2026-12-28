use jiff::{SignedDuration, Timestamp};

const HOURS_IN_A_DAY: i64 = 24;
const SECONDS_IN_A_DAY: i64 = HOURS_IN_A_DAY * 60 * 60;

pub(super) const EXPECTED_COPY_TERM: &str = "a whole number of days from 1; \
     without the key a working copy stays until a human removes it";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopyTerm {
    days: u64,
}

impl CopyTerm {
    pub(super) fn of_days(days: i64) -> Option<Self> {
        u64::try_from(days)
            .ok()
            .filter(|days| *days > 0)
            .map(|days| Self { days })
    }

    pub fn days(self) -> u64 {
        self.days
    }

    pub fn end_after(self, closed_at: Timestamp) -> Option<Timestamp> {
        let seconds = i64::try_from(self.days)
            .ok()?
            .checked_mul(SECONDS_IN_A_DAY)?;
        closed_at
            .checked_add(SignedDuration::from_secs(seconds))
            .ok()
    }
}
