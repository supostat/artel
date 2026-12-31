use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttentionReason {
    Approval,
    AgentQuestion,
    Permission,
    Blocked,
    AttemptCeiling,
    ReturnCeiling,
    CopySetupFailed,
    NoAgentEngaged,
    NoReadySignal,
    TurnTimedOut,
    TurnsKeepFailing,
    SignInRequired,
    ProviderUnavailable,
    GateProtection,
    BaseGateRed,
    ConditionUnknown,
    StackSnapshotFailed,
    RestoreHeld,
    StackRestoreFailed,
    BranchNotReady,
    BranchBehind,
    ForeignLines,
    UnverifiedJournal,
    UnacceptedFiles,
    AgentKeeperLost,
}
