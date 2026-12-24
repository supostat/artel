use jiff::Timestamp;

use super::{SessionOpening, TurnPrompt};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    PrepareCopy,
    OpenSession(SessionOpening),
    StartTurn {
        step: String,
        turn: u64,
        prompt: TurnPrompt,
    },
    WaitForTheProvider {
        until: Timestamp,
    },
    CancelTurn {
        turn: u64,
    },
    RunGate {
        step: String,
        attempt: u64,
        commands: Vec<String>,
    },
    FoldCopy,
}
