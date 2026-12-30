use jiff::Timestamp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AcceptedJournal {
    pub found_by_event: u64,
    pub accepted_at: Timestamp,
    pub survivors_may_still_run: bool,
}

impl AcceptedJournal {
    pub fn has_the_unverified_event(&self, sequence_number: u64) -> bool {
        sequence_number < self.found_by_event
    }
}
