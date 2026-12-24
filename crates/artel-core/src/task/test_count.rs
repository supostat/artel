use super::{FailedCommand, TestCountProblem};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TestCount {
    Known(u64),
    Unknown(FailedCommand),
}

impl TestCount {
    pub(super) fn problem_after(&self, last_known: Option<u64>) -> Option<TestCountProblem> {
        match (self, last_known) {
            (Self::Known(after), Some(before)) if *after < before => {
                Some(TestCountProblem::Fewer {
                    before,
                    after: *after,
                })
            }
            (Self::Known(_), _) => None,
            (Self::Unknown(failed_count), _) => {
                Some(TestCountProblem::Unknown(failed_count.clone()))
            }
        }
    }

    pub(super) fn known(&self) -> Option<u64> {
        match self {
            Self::Known(tests) => Some(*tests),
            Self::Unknown(_) => None,
        }
    }

    pub(super) fn into_failed_count(self) -> Option<FailedCommand> {
        match self {
            Self::Known(_) => None,
            Self::Unknown(failed_count) => Some(failed_count),
        }
    }
}
