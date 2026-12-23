#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checkpoint {
    BeforeTurn { turn: u64 },
    BeforeRestore { event: u64 },
}

impl Checkpoint {
    pub(crate) fn reference(self, task: u64) -> String {
        match self {
            Self::BeforeTurn { turn } => format!("refs/checkpoints/{task}/{turn}"),
            Self::BeforeRestore { event } => {
                format!("refs/checkpoints/{task}/before-restore-{event}")
            }
        }
    }

    pub(crate) fn commit_message(self) -> String {
        match self {
            Self::BeforeTurn { turn } => format!("Checkpoint before turn {turn}"),
            Self::BeforeRestore { event } => format!("Checkpoint before restore {event}"),
        }
    }
}
