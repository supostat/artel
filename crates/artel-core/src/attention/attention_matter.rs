use artel_proto::{AttentionReason, BodyReference};

use super::{DecisionPoint, PermissionRequest};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttentionMatter {
    StepApproval(DecisionPoint),
    AgentQuestion(DecisionPoint),
    AttemptCeiling {
        decision_point: DecisionPoint,
        output: Option<BodyReference>,
    },
    ReturnCeiling(DecisionPoint),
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
}

impl AttentionMatter {
    pub fn reason(&self) -> AttentionReason {
        match self {
            Self::StepApproval(_) => AttentionReason::Approval,
            Self::AgentQuestion(_) => AttentionReason::AgentQuestion,
            Self::AttemptCeiling { .. } => AttentionReason::AttemptCeiling,
            Self::ReturnCeiling(_) => AttentionReason::ReturnCeiling,
            Self::PermissionRequest(_) => AttentionReason::Permission,
            Self::Blocked { .. } => AttentionReason::Blocked,
            Self::CopySetupFailed { .. } => AttentionReason::CopySetupFailed,
            Self::NoAgentEngaged { .. } => AttentionReason::NoAgentEngaged,
            Self::NoReadySignal => AttentionReason::NoReadySignal,
        }
    }

    pub fn decision_point(&self) -> Option<&DecisionPoint> {
        match self {
            Self::StepApproval(decision_point)
            | Self::AgentQuestion(decision_point)
            | Self::AttemptCeiling { decision_point, .. }
            | Self::ReturnCeiling(decision_point) => Some(decision_point),
            Self::PermissionRequest(_)
            | Self::Blocked { .. }
            | Self::CopySetupFailed { .. }
            | Self::NoAgentEngaged { .. }
            | Self::NoReadySignal => None,
        }
    }
}
