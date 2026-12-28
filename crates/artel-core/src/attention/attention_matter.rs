use artel_proto::{AttentionReason, BodyReference};
use jiff::Timestamp;

use super::{DecisionPoint, PermissionRequest};
use crate::task::FailedCommand;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttentionMatter {
    StepApproval {
        decision_point: DecisionPoint,
        failed_count: Option<FailedCommand>,
    },
    AgentQuestion(DecisionPoint),
    AttemptCeiling {
        decision_point: DecisionPoint,
        output: Option<BodyReference>,
    },
    ReturnCeiling(DecisionPoint),
    GateProtection {
        decision_point: DecisionPoint,
        failed_count: Option<FailedCommand>,
    },
    BaseGateRed {
        decision_point: DecisionPoint,
        red_commands: Vec<FailedCommand>,
        failed_count: Option<FailedCommand>,
    },
    ConditionUnknown {
        decision_point: DecisionPoint,
        output: Option<BodyReference>,
    },
    StackSnapshotFailed {
        decision_point: DecisionPoint,
        output: Option<BodyReference>,
    },
    RestoreHeld {
        decision_point: DecisionPoint,
        output: Option<BodyReference>,
    },
    StackRestoreFailed {
        decision_point: DecisionPoint,
        output: Option<BodyReference>,
    },
    BranchNotReady {
        decision_point: DecisionPoint,
        output_of_the_sync: Option<BodyReference>,
    },
    BranchBehind(DecisionPoint),
    PermissionRequest(PermissionRequest),
    Blocked {
        reason: String,
    },
    CopySetupFailed {
        exit_code: Option<i32>,
        timed_out: bool,
        output: Option<BodyReference>,
    },
    NoAgentEngaged {
        reason: String,
        rejections: Option<BodyReference>,
    },
    NoReadySignal,
    TurnTimedOut,
    TurnsKeepFailing {
        failed_turns_in_a_row: u64,
        last_failure: Option<BodyReference>,
    },
    SignInRequired {
        agent: Option<String>,
        failure: Option<BodyReference>,
    },
    ProviderUnavailable {
        agent: Option<String>,
        began_at: Timestamp,
        next_turn_at: Option<Timestamp>,
        last_failure: Option<BodyReference>,
    },
}

impl AttentionMatter {
    pub fn reason(&self) -> AttentionReason {
        match self {
            Self::StepApproval { .. } => AttentionReason::Approval,
            Self::AgentQuestion(_) => AttentionReason::AgentQuestion,
            Self::AttemptCeiling { .. } => AttentionReason::AttemptCeiling,
            Self::ReturnCeiling(_) => AttentionReason::ReturnCeiling,
            Self::GateProtection { .. } => AttentionReason::GateProtection,
            Self::BaseGateRed { .. } => AttentionReason::BaseGateRed,
            Self::ConditionUnknown { .. } => AttentionReason::ConditionUnknown,
            Self::StackSnapshotFailed { .. } => AttentionReason::StackSnapshotFailed,
            Self::RestoreHeld { .. } => AttentionReason::RestoreHeld,
            Self::StackRestoreFailed { .. } => AttentionReason::StackRestoreFailed,
            Self::BranchNotReady { .. } => AttentionReason::BranchNotReady,
            Self::BranchBehind(_) => AttentionReason::BranchBehind,
            Self::PermissionRequest(_) => AttentionReason::Permission,
            Self::Blocked { .. } => AttentionReason::Blocked,
            Self::CopySetupFailed { .. } => AttentionReason::CopySetupFailed,
            Self::NoAgentEngaged { .. } => AttentionReason::NoAgentEngaged,
            Self::NoReadySignal => AttentionReason::NoReadySignal,
            Self::TurnTimedOut => AttentionReason::TurnTimedOut,
            Self::TurnsKeepFailing { .. } => AttentionReason::TurnsKeepFailing,
            Self::SignInRequired { .. } => AttentionReason::SignInRequired,
            Self::ProviderUnavailable { .. } => AttentionReason::ProviderUnavailable,
        }
    }

    pub fn decision_point(&self) -> Option<&DecisionPoint> {
        match self {
            Self::StepApproval { decision_point, .. }
            | Self::AgentQuestion(decision_point)
            | Self::AttemptCeiling { decision_point, .. }
            | Self::ReturnCeiling(decision_point)
            | Self::GateProtection { decision_point, .. }
            | Self::BaseGateRed { decision_point, .. }
            | Self::ConditionUnknown { decision_point, .. }
            | Self::StackSnapshotFailed { decision_point, .. }
            | Self::RestoreHeld { decision_point, .. }
            | Self::StackRestoreFailed { decision_point, .. }
            | Self::BranchNotReady { decision_point, .. }
            | Self::BranchBehind(decision_point) => Some(decision_point),
            Self::PermissionRequest(_)
            | Self::Blocked { .. }
            | Self::CopySetupFailed { .. }
            | Self::NoAgentEngaged { .. }
            | Self::NoReadySignal
            | Self::TurnTimedOut
            | Self::TurnsKeepFailing { .. }
            | Self::SignInRequired { .. }
            | Self::ProviderUnavailable { .. } => None,
        }
    }
}
