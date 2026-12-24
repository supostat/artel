const RETURNS_IN_A_ROW_BEFORE_THE_HUMAN_IS_ASKED: u64 = 2;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct BranchReturns {
    before_the_gate: u64,
    after_the_gate: u64,
}

impl BranchReturns {
    pub(super) fn used_up(self) -> Option<u64> {
        let returns_in_a_row = self.before_the_gate + self.after_the_gate;
        (returns_in_a_row >= RETURNS_IN_A_ROW_BEFORE_THE_HUMAN_IS_ASKED).then_some(returns_in_a_row)
    }

    pub(super) fn count_one_before_the_gate(&mut self) {
        self.before_the_gate += 1;
    }

    pub(super) fn count_one_after_the_gate(&mut self) {
        self.after_the_gate += 1;
    }

    pub(super) fn forget_those_before_the_gate(&mut self) {
        self.before_the_gate = 0;
    }
}
