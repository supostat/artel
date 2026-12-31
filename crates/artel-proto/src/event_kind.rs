use std::ops::Not;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{
    AttentionReason, CheckKind, CheckStage, CheckedBranch, CheckedCopy, ChoiceAboutFiles,
    ChoiceAboutProcesses, ContinuedTask, CopyProblem, CopyScript, FinishedSync, MessageDelivery,
    PermissionOption, PlannedRuns, ProviderFailure, QuickPoints, ReadinessCancellation,
    RestorePoint, RunPoints, SignalSource, StepLeave, StepMode, SyncMethod, SyncPolicy,
    TaskAddress, TaskFinish, TaskOutcome, TaskStep, UnverifiedJournalReason, WrittenRemark,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventKind {
    DaemonStarted {
        #[serde(default, skip_serializing_if = "Not::not")]
        keeps_ledger: bool,
    },
    DaemonStopped,
    ProjectRegistered {
        path: String,
    },
    SettingsChanged {
        #[serde(skip_serializing_if = "Option::is_none")]
        shared_config_sha256: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        accepted_files_sha256: Option<String>,
    },
    JournalRepaired {
        file: String,
        dropped_bytes: u64,
    },
    ForeignLinesFound {
        file: String,
        foreign: u64,
        returned: u64,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        lost: Vec<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unverified: Option<u64>,
    },
    ForeignLinesSeen {
        found: u64,
    },
    UnverifiedJournalFound {
        reason: UnverifiedJournalReason,
        lines: u64,
    },
    UnverifiedJournalAccepted {
        found: u64,
    },
    UnacceptedFilesFound {
        files: Vec<String>,
        at_work: Vec<String>,
    },
    UnacceptedFilesDecided {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        choice: Option<ChoiceAboutFiles>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        revision_before: Option<String>,
        revision_after: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rejected: Option<String>,
    },
    OperatorChannelRefused {
        operation: String,
    },
    TaskCreated {
        title: String,
        workflow: String,
        steps: Vec<TaskStep>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        protect: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        base_gate: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        count: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        finish: Option<TaskFinish>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sync: Option<SyncPolicy>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        continues: Option<ContinuedTask>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        remarks: Vec<WrittenRemark>,
        #[serde(default, skip_serializing_if = "Not::not")]
        stack_state: bool,
    },
    StepEntered,
    StepPassed,
    StepReturned {
        to: String,
    },
    StepLeaveRequested(StepLeave),
    StepSkipped {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unmet_condition: Option<String>,
    },
    TaskPaused,
    TaskResumed,
    StepsChanged {
        steps: Vec<TaskStep>,
    },
    TaskClosed {
        outcome: TaskOutcome,
        steps: u64,
        returns: u64,
        #[serde(rename = "agent_time")]
        agent_milliseconds: u64,
        #[serde(rename = "human_wait")]
        human_wait_milliseconds: u64,
    },
    CopyCreated {
        directory: String,
        branch: String,
        base: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_branch: Option<String>,
    },
    CopyScriptFinished {
        script: CopyScript,
        #[serde(skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
        #[serde(default, skip_serializing_if = "Not::not")]
        timed_out: bool,
    },
    CopyRemoved {
        directory: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after_days: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        checkpoint: Option<String>,
    },
    CopyKept {
        reason: String,
    },
    CheckpointSaved {
        reference: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        commit: Option<String>,
    },
    CheckpointRestored {
        reference: String,
    },
    RestoreRequested {
        to: RestorePoint,
    },
    RestoreCancelled,
    AgentStarted {
        pid: u32,
        started_at: Timestamp,
    },
    AgentKeeperLost {
        pid: u32,
        started_at: Timestamp,
        kept_task: TaskAddress,
    },
    UnknownProcessesFound {
        processes: Vec<String>,
    },
    LeftProcessesDecided {
        choice: ChoiceAboutProcesses,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        ended: Vec<u32>,
    },
    AgentCapabilities {
        load_session: bool,
        mcp_http: bool,
        mcp_sse: bool,
        modes: Vec<String>,
    },
    PermissionModeSet {
        mode: String,
    },
    PermissionModeChanged {
        #[serde(skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        to: String,
    },
    AgentRejected {
        reason: String,
    },
    EngagementFailed {
        reason: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        next_turn_at: Option<Timestamp>,
    },
    SessionOpened {
        session: String,
    },
    SessionLoaded {
        session: String,
    },
    ToolsConnected,
    TurnStarted,
    AgentMessage,
    ToolCall {
        call: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        kind: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        status: Option<String>,
    },
    TurnEnded {
        stop_reason: String,
    },
    TurnTimedOut,
    TurnInterrupted {
        #[serde(skip_serializing_if = "Option::is_none")]
        failure: Option<ProviderFailure>,
        #[serde(skip_serializing_if = "Option::is_none")]
        next_agent: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        next_turn_at: Option<Timestamp>,
    },
    ProviderPauseEnded,
    ReadySignalled {
        source: SignalSource,
    },
    GateStarted {
        command: String,
        pid: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        started_at: Option<Timestamp>,
    },
    GateCommandFinished {
        command: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
        #[serde(default, skip_serializing_if = "Not::not")]
        timed_out: bool,
    },
    GateFinished {
        passed: bool,
    },
    GateCancelled,
    CheckCommandStarted {
        check: CheckKind,
        command: String,
        pid: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        started_at: Option<Timestamp>,
    },
    CheckCommandFinished {
        check: CheckKind,
        command: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
        #[serde(default, skip_serializing_if = "Not::not")]
        timed_out: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tests: Option<u64>,
    },
    CheckFinished {
        check: CheckKind,
        passed: bool,
    },
    CheckCancelled {
        check: CheckKind,
    },
    BranchChecked(CheckedBranch),
    BranchSyncStarted {
        method: SyncMethod,
        main_commit: String,
        after_event: u64,
        pid: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        started_at: Option<Timestamp>,
    },
    BranchSyncCancelled,
    BranchSyncFinished(FinishedSync),
    StepChecked {
        commit: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        protected_files: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        uncommitted: Option<Vec<String>>,
    },
    MessageQueued {
        delivery: MessageDelivery,
    },
    MessageEdited {
        message: u64,
    },
    MessageRemoved {
        message: u64,
    },
    MessageDelivered {
        message: u64,
    },
    ModeSwitched {
        mode: StepMode,
    },
    TurnStopped,
    RemarkAdded(WrittenRemark),
    StepApproved,
    StepRejected,
    AttentionRaised {
        reason: AttentionReason,
    },
    AttentionResolved {
        raised: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        choice: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    PermissionRequested {
        request: String,
        description: String,
        options: Vec<PermissionOption>,
    },
    PermissionDecided {
        request: String,
        option: String,
    },
    ToolAsk {
        question: String,
        options: Vec<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        recommended: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        rationale: Option<String>,
    },
    ToolBlocked {
        reason: String,
    },
    ToolStepDone,
    ReadinessStarted,
    ReadinessPointsFound(QuickPoints),
    ReadinessRunsPlanned(PlannedRuns),
    ReadinessStageStarted {
        copy: CheckedCopy,
        stage: CheckStage,
    },
    ReadinessFinished(RunPoints),
    ReadinessCancelled {
        reason: ReadinessCancellation,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        copy_problems: Vec<CopyProblem>,
    },
    #[serde(other)]
    Unrecognized,
}
