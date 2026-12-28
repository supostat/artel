use artel_proto::{
    CheckedBranch, CopyScript, FinishedSync, MessageDelivery, ProviderFailure, RestorePoint,
    StepLeave, StepMode,
};
use serde_json::Value;

use super::{ReadySignal, Remark};
use crate::attention::{AgentQuestion, AttentionAnswer, PermissionRequest};
use crate::workflow::StepPlan;

#[derive(Debug, Clone, PartialEq)]
pub enum TaskCommand {
    RecordCopyScript {
        script: CopyScript,
        exit_code: Option<i32>,
        timed_out: bool,
    },
    RecordSessionOpened {
        role: String,
        agent: String,
        model: Option<String>,
        session: String,
    },
    RecordEngagementFailed {
        role: String,
        reason: String,
    },
    RecordToolsConnected,
    RecordTurnStarted {
        turn: u64,
    },
    RecordTurnEnded {
        turn: u64,
        stop_reason: String,
        usage: Option<Value>,
    },
    RecordTurnTimedOut {
        turn: u64,
    },
    RecordTurnInterrupted {
        turn: u64,
        provider_failure: Option<ProviderFailure>,
        candidates: Vec<String>,
    },
    SignalReady(ReadySignal),
    AskHuman {
        turn: u64,
        question: AgentQuestion,
    },
    ReportBlocked {
        turn: u64,
        reason: String,
    },
    RequestPermission {
        turn: u64,
        request: PermissionRequest,
    },
    RecordGateCommand {
        attempt: u64,
        command: String,
        exit_code: Option<i32>,
        timed_out: bool,
        duration_milliseconds: u64,
    },
    RecordGateFinished {
        attempt: u64,
        passed: bool,
    },
    RecordBaseGateCommand {
        command: String,
        exit_code: Option<i32>,
        timed_out: bool,
        duration_milliseconds: u64,
    },
    RecordBaseGateFinished {
        passed: bool,
    },
    RecordConditionCommand {
        command: String,
        exit_code: Option<i32>,
        timed_out: bool,
        duration_milliseconds: u64,
    },
    RecordConditionFinished {
        passed: bool,
    },
    RecordStackSnapshotCommand {
        command: String,
        exit_code: Option<i32>,
        timed_out: bool,
        duration_milliseconds: u64,
    },
    RecordStackSnapshotFinished {
        passed: bool,
    },
    RequestRestore {
        to: RestorePoint,
    },
    RecordFilesNotReturned,
    RecordStackRestoreCommand {
        command: String,
        exit_code: Option<i32>,
        timed_out: bool,
        duration_milliseconds: u64,
    },
    RecordStackRestoreFinished {
        passed: bool,
    },
    RecordQuickCheckCommand {
        turn: u64,
        command: String,
        exit_code: Option<i32>,
        timed_out: bool,
        duration_milliseconds: u64,
    },
    RecordQuickCheckFinished {
        turn: u64,
        passed: bool,
    },
    RecordTestCountCommand {
        command: String,
        exit_code: Option<i32>,
        timed_out: bool,
        duration_milliseconds: u64,
        tests: Option<u64>,
    },
    RecordTestCountFinished {
        passed: bool,
    },
    RecordBranchCheck(CheckedBranch),
    RecordBranchSync(FinishedSync),
    RecordStepCheck {
        commit: String,
        protected_files: Vec<String>,
        uncommitted: Option<Vec<String>>,
    },
    AddRemark(Remark),
    ApproveStep,
    RejectStep,
    AnswerAttention {
        attention: u64,
        answer: AttentionAnswer,
    },
    QueueMessage {
        delivery: MessageDelivery,
    },
    EditMessage {
        message: u64,
    },
    RemoveMessage {
        message: u64,
    },
    SwitchMode {
        mode: StepMode,
    },
    LeaveStep(StepLeave),
    ChangeSteps(StepPlan),
    Pause,
    Resume,
    Stop,
    Abandon,
}

impl TaskCommand {
    pub(super) fn waits_for_the_end_of_a_restore(&self) -> bool {
        matches!(
            self,
            Self::SignalReady(ReadySignal::FromHuman)
                | Self::ApproveStep
                | Self::RejectStep
                | Self::LeaveStep(_)
                | Self::ChangeSteps(_)
        )
    }
}
