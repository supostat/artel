use super::TurnPrompt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    PrepareCopy,
    OpenSession {
        role: String,
    },
    StartTurn {
        step: String,
        turn: u64,
        prompt: TurnPrompt,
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
