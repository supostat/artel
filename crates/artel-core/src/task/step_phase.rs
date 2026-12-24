use jiff::Timestamp;

use super::FailedCommand;
use super::attention_subject::AttentionSubject;
use super::quick_check::QuickCheck;
use super::standstill::Standstill;
use super::step_check::StepCheck;
use super::turn_course::TurnCourse;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum StepPhase {
    Standing {
        cause: Standstill,
    },
    TurnRunning {
        turn: u64,
        started_at: Timestamp,
        course: TurnCourse,
    },
    TurnOrphaned {
        turn: u64,
        course: TurnCourse,
    },
    QuickCheckRunning(QuickCheck),
    GateRunning {
        failed_command: Option<FailedCommand>,
    },
    StepCheckRunning,
    AtGateProtection(StepCheck),
    AwaitingApproval {
        step_check: Option<StepCheck>,
    },
    AtAttemptCeiling {
        failed_command: Option<FailedCommand>,
    },
    AtReturnCeiling,
    Passing {
        accepted_commit: Option<String>,
    },
    Returning,
}

impl StepPhase {
    pub(super) const QUIET: Self = Self::Standing {
        cause: Standstill::Quiet,
    };

    pub(super) fn awaited_subject(&self) -> Option<AttentionSubject> {
        match self {
            Self::AtGateProtection(_) => Some(AttentionSubject::GateProtection),
            Self::AwaitingApproval { .. } => Some(AttentionSubject::StepApproval),
            Self::AtAttemptCeiling { .. } => Some(AttentionSubject::AttemptCeiling),
            Self::AtReturnCeiling => Some(AttentionSubject::ReturnCeiling),
            Self::Standing {
                cause: Standstill::NoReadySignal,
            } => Some(AttentionSubject::NoReadySignal),
            Self::Standing {
                cause: Standstill::Blocked { .. },
            } => Some(AttentionSubject::Blocked),
            Self::Standing {
                cause: Standstill::TurnTimedOut,
            } => Some(AttentionSubject::TurnTimedOut),
            Self::Standing {
                cause: Standstill::TurnsKeepFailing { .. },
            } => Some(AttentionSubject::TurnsKeepFailing),
            Self::Standing {
                cause: Standstill::SignInRequired { .. },
            } => Some(AttentionSubject::SignInRequired),
            Self::Standing {
                cause:
                    Standstill::Quiet
                    | Standstill::StoppedByTheHuman
                    | Standstill::RetryAsked
                    | Standstill::ProviderPause { .. }
                    | Standstill::ProviderUnavailable,
            }
            | Self::TurnRunning { .. }
            | Self::TurnOrphaned { .. }
            | Self::QuickCheckRunning(_)
            | Self::GateRunning { .. }
            | Self::StepCheckRunning
            | Self::Passing { .. }
            | Self::Returning => None,
        }
    }
}
