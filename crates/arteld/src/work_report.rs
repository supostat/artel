use artel_agents::SessionEvent;
use artel_proto::TaskAddress;
use artel_worktree::ScriptOutcome;
use jiff::Timestamp;

use crate::copy_preparation::CopyPreparation;
use crate::session_engagement::SessionEngagement;

pub struct WorkReport {
    pub task: TaskAddress,
    pub news: WorkNews,
}

pub enum WorkNews {
    CopyPrepared(CopyPreparation),
    CopyFolded(Result<ScriptOutcome, String>),
    SessionEngaged {
        session: u64,
        engagement: SessionEngagement,
    },
    CheckpointSaved {
        turn: u64,
        changes_of_the_copy: Result<Option<String>, String>,
    },
    GateCommandStarted {
        gate: u64,
        attempt: u64,
        command: String,
        pid: u32,
        started_at: Option<Timestamp>,
    },
    GateCommandFinished {
        gate: u64,
        attempt: u64,
        command: String,
        exit_code: Option<i32>,
        timed_out: bool,
        duration_milliseconds: u64,
        output: String,
    },
    GateFinished {
        gate: u64,
        attempt: u64,
        passed: bool,
    },
    ProviderPauseWaitedOut {
        until: Timestamp,
    },
    FromSession {
        session: u64,
        event: SessionEvent,
    },
}
