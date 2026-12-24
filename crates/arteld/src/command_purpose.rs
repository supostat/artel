use artel_proto::Occurrence;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandPurpose {
    BaseGate,
    Gate { attempt: u64 },
    QuickCheck { turn: u64 },
    TestCount,
}

impl CommandPurpose {
    pub fn marked_on(self, occurrence: Occurrence) -> Occurrence {
        match self {
            Self::BaseGate | Self::TestCount => occurrence,
            Self::Gate { attempt } => Occurrence {
                attempt: Some(attempt),
                ..occurrence
            },
            Self::QuickCheck { turn } => Occurrence {
                turn: Some(turn),
                ..occurrence
            },
        }
    }
}
