use artel_proto::{BranchLag, SyncMethod};
use jiff::Timestamp;

use super::attention_subject::AttentionSubject;
use super::quick_check::QuickCheck;
use super::stack_commands_failure::StackCommandsFailure;
use super::standstill::Standstill;
use super::step_check::StepCheck;
use super::sync_after_check::SyncAfterCheck;
use super::test_count::TestCount;
use super::test_count_moment::TestCountMoment;
use super::turn_course::TurnCourse;
use super::{BranchObstacle, FailedCommand};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum StepPhase {
    ConditionRunning {
        failed_command: Option<FailedCommand>,
    },
    AtUnknownCondition {
        broken_command: Option<FailedCommand>,
    },
    StackSnapshotRunning {
        failed_command: Option<FailedCommand>,
        then: Standstill,
    },
    AtFailedStackSnapshot {
        failure: StackCommandsFailure,
        then: Standstill,
    },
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
    BranchCheckRunning {
        sync: SyncAfterCheck,
    },
    AtBranchBehind {
        lag: BranchLag,
    },
    BranchSyncRunning {
        method: SyncMethod,
        main_commit: String,
        tests_before: Option<u64>,
    },
    AtBranchNotReady {
        obstacle: BranchObstacle,
        step_check: Option<StepCheck>,
    },
    GateRunning {
        failed_command: Option<FailedCommand>,
    },
    CountingTests {
        moment: TestCountMoment,
        test_count: Option<TestCount>,
    },
    StepCheckRunning {
        test_count: Option<TestCount>,
    },
    AtGateProtection(StepCheck),
    AwaitingApproval(StepCheck),
    AtAttemptCeiling {
        failed_command: Option<FailedCommand>,
    },
    AtReturnCeiling,
    Passing(StepCheck),
    Returning,
}

impl StepPhase {
    pub(super) const QUIET: Self = Self::Standing {
        cause: Standstill::Quiet,
    };

    pub(super) fn runs_work_to_stop_before_a_leave(&self) -> bool {
        matches!(
            self,
            Self::ConditionRunning { .. }
                | Self::StackSnapshotRunning { .. }
                | Self::TurnRunning { .. }
                | Self::TurnOrphaned { .. }
                | Self::QuickCheckRunning(_)
                | Self::BranchSyncRunning { .. }
                | Self::GateRunning { .. }
                | Self::CountingTests { .. }
        )
    }

    pub(super) fn follows_the_gate_at_once(&self) -> bool {
        matches!(
            self,
            Self::CountingTests {
                moment: TestCountMoment::AfterTheGate,
                ..
            } | Self::StepCheckRunning { .. }
                | Self::AtGateProtection(_)
                | Self::AwaitingApproval(_)
                | Self::AtBranchNotReady {
                    step_check: Some(_),
                    ..
                }
                | Self::Passing(_)
        )
    }

    pub(super) fn awaited_subject(&self) -> Option<AttentionSubject> {
        match self {
            Self::AtUnknownCondition { .. } => Some(AttentionSubject::ConditionUnknown),
            Self::AtFailedStackSnapshot { .. } => Some(AttentionSubject::StackSnapshotFailed),
            Self::AtBranchBehind { .. } => Some(AttentionSubject::BranchBehind),
            Self::AtBranchNotReady { .. } => Some(AttentionSubject::BranchNotReady),
            Self::AtGateProtection(_) => Some(AttentionSubject::GateProtection),
            Self::AwaitingApproval(_) => Some(AttentionSubject::StepApproval),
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
            | Self::ConditionRunning { .. }
            | Self::StackSnapshotRunning { .. }
            | Self::TurnRunning { .. }
            | Self::TurnOrphaned { .. }
            | Self::QuickCheckRunning(_)
            | Self::BranchCheckRunning { .. }
            | Self::BranchSyncRunning { .. }
            | Self::GateRunning { .. }
            | Self::CountingTests { .. }
            | Self::StepCheckRunning { .. }
            | Self::Passing(_)
            | Self::Returning => None,
        }
    }
}
