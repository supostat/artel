#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checkpoint {
    BeforeTurn { turn: u64 },
    BeforeRestore { event: u64 },
    OfStepCheck { after_event: u64 },
    BeforeSync { after_event: u64 },
    BeforeReopening { event: u64 },
    BeforeRemoval,
}

impl Checkpoint {
    pub fn reference(self, task: u64) -> String {
        match self {
            Self::BeforeTurn { turn } => format!("refs/checkpoints/{task}/{turn}"),
            Self::BeforeRestore { event } => {
                format!("refs/checkpoints/{task}/before-restore-{event}")
            }
            Self::OfStepCheck { after_event } => {
                format!("refs/checkpoints/{task}/step-check-{after_event}")
            }
            Self::BeforeSync { after_event } => {
                format!("refs/checkpoints/{task}/before-sync-{after_event}")
            }
            Self::BeforeReopening { event } => {
                format!("refs/checkpoints/{task}/before-reopening-{event}")
            }
            Self::BeforeRemoval => format!("refs/checkpoints/{task}/before-removal"),
        }
    }

    pub(crate) fn commit_message(self) -> String {
        match self {
            Self::BeforeTurn { turn } => format!("Checkpoint before turn {turn}"),
            Self::BeforeRestore { event } => format!("Checkpoint before restore {event}"),
            Self::OfStepCheck { after_event } => {
                format!("Checkpoint of the step check after event {after_event}")
            }
            Self::BeforeSync { after_event } => {
                format!("Checkpoint before the sync after event {after_event}")
            }
            Self::BeforeReopening { event } => format!("Checkpoint before reopening {event}"),
            Self::BeforeRemoval => "Checkpoint before the removal".to_owned(),
        }
    }
}
