use super::FailedCommand;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestCountProblem {
    Fewer { before: u64, after: u64 },
    Unknown(FailedCommand),
}

impl TestCountProblem {
    pub(crate) fn description(&self) -> String {
        match self {
            Self::Fewer { before, after } => {
                format!("The number of tests went down: {before} before, {after} now")
            }
            Self::Unknown(failed_count) => {
                format!("The number of tests is unknown: {}", failed_count.failure())
            }
        }
    }

    pub(super) fn failed_count(self) -> Option<FailedCommand> {
        match self {
            Self::Fewer { .. } => None,
            Self::Unknown(failed_count) => Some(failed_count),
        }
    }
}
