use jiff::Timestamp;

use super::FailedGateCommand;
use super::attention_subject::AttentionSubject;
use super::standstill::Standstill;
use super::turn_signal::TurnSignal;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum StepPhase {
    Standing {
        cause: Standstill,
    },
    TurnRunning {
        turn: u64,
        started_at: Timestamp,
        signal: Option<TurnSignal>,
        stop_requested: bool,
    },
    TurnOrphaned {
        turn: u64,
        signal: Option<TurnSignal>,
        stop_requested: bool,
    },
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

impl StepPhase {
    pub(super) const QUIET: Self = Self::Standing {
        cause: Standstill::Quiet,
    };

    pub(super) fn awaited_subject(&self) -> Option<AttentionSubject> {
        match self {
            Self::AwaitingApproval => Some(AttentionSubject::StepApproval),
            Self::AtAttemptCeiling { .. } => Some(AttentionSubject::AttemptCeiling),
            Self::AtReturnCeiling => Some(AttentionSubject::ReturnCeiling),
            Self::Standing {
                cause: Standstill::NoReadySignal,
            } => Some(AttentionSubject::NoReadySignal),
            Self::Standing {
                cause: Standstill::Blocked { .. },
            } => Some(AttentionSubject::Blocked),
            Self::Standing {
                cause: Standstill::Quiet,
            }
            | Self::TurnRunning { .. }
            | Self::TurnOrphaned { .. }
            | Self::GateRunning { .. }
            | Self::Passing
            | Self::Returning => None,
        }
    }
}
