use jiff::Timestamp;

use super::{FailedGateCommand, TurnPrompt};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum StepPhase {
    TurnDue {
        prompt: TurnPrompt,
    },
    TurnRunning {
        turn: u64,
        started_at: Timestamp,
        ready_signalled: bool,
    },
    TurnOrphaned {
        turn: u64,
        ready_signalled: bool,
    },
    Idle,
    GateRunning {
        failed_command: Option<FailedGateCommand>,
    },
    AwaitingApproval,
    AtAttemptCeiling {
        failed_command: Option<FailedGateCommand>,
    },
    AtReturnCeiling,
    Passing,
    Returning,
}
