use artel_proto::{CheckKind, Occurrence};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandPurpose {
    BaseGate,
    Condition { step: String },
    StackSnapshot { number: u64 },
    StackRestore { restore: u64, state: u64 },
    Gate { attempt: u64 },
    QuickCheck { turn: u64 },
    TestCount,
}

impl CommandPurpose {
    pub fn check(&self) -> Option<CheckKind> {
        match self {
            Self::BaseGate => Some(CheckKind::BaseGate),
            Self::Condition { .. } => Some(CheckKind::Condition),
            Self::StackSnapshot { .. } => Some(CheckKind::StackSnapshot),
            Self::StackRestore { .. } => Some(CheckKind::StackRestore),
            Self::Gate { .. } => None,
            Self::QuickCheck { .. } => Some(CheckKind::Quick),
            Self::TestCount => Some(CheckKind::TestCount),
        }
    }

    pub fn marked_on(&self, occurrence: Occurrence) -> Occurrence {
        match self {
            Self::BaseGate
            | Self::Condition { .. }
            | Self::StackSnapshot { .. }
            | Self::StackRestore { .. }
            | Self::TestCount => occurrence,
            Self::Gate { attempt } => Occurrence {
                attempt: Some(*attempt),
                ..occurrence
            },
            Self::QuickCheck { turn } => Occurrence {
                turn: Some(*turn),
                ..occurrence
            },
        }
    }
}
