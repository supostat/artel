use std::ops::AddAssign;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GateTally {
    pub visits: u64,
    pub passed_first_attempt: u64,
    pub attempts: u64,
    pub turns: u64,
    pub ceiling_stops: u64,
}

impl AddAssign for GateTally {
    fn add_assign(&mut self, tally_of_another_journal: Self) {
        self.visits += tally_of_another_journal.visits;
        self.passed_first_attempt += tally_of_another_journal.passed_first_attempt;
        self.attempts += tally_of_another_journal.attempts;
        self.turns += tally_of_another_journal.turns;
        self.ceiling_stops += tally_of_another_journal.ceiling_stops;
    }
}
