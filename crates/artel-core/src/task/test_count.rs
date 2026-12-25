use super::FailedCommand;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TestCount {
    Known(u64),
    Unknown(FailedCommand),
}

impl TestCount {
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
