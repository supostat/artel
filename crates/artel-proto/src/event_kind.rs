use serde::{Deserialize, Serialize};

use crate::{AttentionReason, CeilingChoice, CopyScript, SignalSource, TaskOutcome, TaskStep};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventKind {
    DaemonStarted,
    JournalRepaired {
        file: String,
        dropped_bytes: u64,
    },
    TaskCreated {
        title: String,
        workflow: String,
        steps: Vec<TaskStep>,
    },
    StepEntered,
    StepPassed,
    StepReturned {
        to: String,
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
    CopyScriptFinished {
        script: CopyScript,
        #[serde(skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
    },
    SessionOpened {
        session: String,
    },
    TurnStarted,
    AgentMessage,
    TurnEnded {
        stop_reason: String,
    },
    TurnInterrupted,
    ReadySignalled {
        source: SignalSource,
    },
    GateCommandFinished {
        command: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
    },
    GateFinished {
        passed: bool,
    },
    RemarkAdded {
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        file: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        line: Option<u32>,
    },
    StepApproved,
    StepRejected,
    AttentionRaised {
        reason: AttentionReason,
    },
    AttentionResolved {
        raised: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        choice: Option<CeilingChoice>,
    },
    #[serde(other)]
    Unrecognized,
}
