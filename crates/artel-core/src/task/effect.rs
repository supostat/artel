use jiff::Timestamp;

use super::TurnPrompt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    PrepareCopy,
    OpenSession {
        role: String,
        agent_of_the_step: Option<String>,
        refused_agents: Vec<String>,
    },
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
