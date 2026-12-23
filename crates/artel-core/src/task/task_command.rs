use artel_proto::{CeilingChoice, CopyScript};
use serde_json::Value;

use super::{ReadySignal, Remark};

#[derive(Debug, Clone, PartialEq)]
pub enum TaskCommand {
    RecordCopyScript {
        script: CopyScript,
        exit_code: Option<i32>,
    },
    RecordSessionOpened {
        role: String,
        agent: String,
        model: Option<String>,
        session: String,
    },
    RecordTurnStarted {
        turn: u64,
    },
    RecordTurnEnded {
        turn: u64,
        stop_reason: String,
        usage: Option<Value>,
    },
    RecordTurnInterrupted {
        turn: u64,
    },
    SignalReady(ReadySignal),
    RecordGateCommand {
        attempt: u64,
        command: String,
        exit_code: Option<i32>,
        duration_milliseconds: u64,
    },
    RecordGateFinished {
        attempt: u64,
        passed: bool,
    },
    AddRemark(Remark),
    ApproveStep,
    RejectStep,
    AnswerCeiling {
        attention: u64,
        choice: CeilingChoice,
    },
}
