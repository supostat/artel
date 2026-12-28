use artel_proto::AttentionReason;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum AttentionSubject {
    StepApproval,
    AttemptCeiling,
    ReturnCeiling,
    NoReadySignal,
    Blocked,
    CopySetupFailed,
    NoAgentEngaged,
    TurnTimedOut,
    TurnsKeepFailing,
    SignInRequired,
    ProviderUnavailable,
    GateProtection,
    BaseGateRed,
    ConditionUnknown,
    StackSnapshotFailed,
    RestoreHeld,
    StackRestoreFailed { restore: u64 },
    BranchNotReady,
    BranchBehind,
    AgentQuestion { asked: u64 },
    Permission { request: String },
}

impl AttentionSubject {
    pub(super) fn reason(&self) -> AttentionReason {
        match self {
            Self::StepApproval => AttentionReason::Approval,
            Self::AttemptCeiling => AttentionReason::AttemptCeiling,
            Self::ReturnCeiling => AttentionReason::ReturnCeiling,
            Self::NoReadySignal => AttentionReason::NoReadySignal,
            Self::Blocked => AttentionReason::Blocked,
            Self::CopySetupFailed => AttentionReason::CopySetupFailed,
            Self::NoAgentEngaged => AttentionReason::NoAgentEngaged,
            Self::TurnTimedOut => AttentionReason::TurnTimedOut,
            Self::TurnsKeepFailing => AttentionReason::TurnsKeepFailing,
            Self::SignInRequired => AttentionReason::SignInRequired,
            Self::ProviderUnavailable => AttentionReason::ProviderUnavailable,
            Self::GateProtection => AttentionReason::GateProtection,
            Self::BaseGateRed => AttentionReason::BaseGateRed,
            Self::ConditionUnknown => AttentionReason::ConditionUnknown,
            Self::StackSnapshotFailed => AttentionReason::StackSnapshotFailed,
            Self::RestoreHeld => AttentionReason::RestoreHeld,
            Self::StackRestoreFailed { .. } => AttentionReason::StackRestoreFailed,
            Self::BranchNotReady => AttentionReason::BranchNotReady,
            Self::BranchBehind => AttentionReason::BranchBehind,
            Self::AgentQuestion { .. } => AttentionReason::AgentQuestion,
            Self::Permission { .. } => AttentionReason::Permission,
        }
    }
}
