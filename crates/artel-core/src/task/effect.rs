use artel_proto::{RestorePoint, SyncMethod};
use jiff::Timestamp;

use super::{SessionOpening, TurnPrompt};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    PrepareCopy,
    RunBaseGate {
        commands: Vec<String>,
    },
    CountTests {
        command: String,
    },
    CheckCondition {
        step: String,
        commands: Vec<String>,
    },
    SaveStackState {
        number: u64,
    },
    ReturnFiles {
        number: u64,
        to: RestorePoint,
    },
    ReturnStackState {
        number: u64,
        state: u64,
    },
    OpenSession(SessionOpening),
    StartTurn {
        step: String,
        turn: u64,
        prompt: TurnPrompt,
    },
    WaitForTheProvider {
        until: Timestamp,
    },
    CancelTurn {
        turn: u64,
    },
    RunQuickCheck {
        step: String,
        turn: u64,
        commands: Vec<String>,
    },
    RunGate {
        step: String,
        attempt: u64,
        commands: Vec<String>,
    },
    CheckBranch {
        step: String,
    },
    SynchronizeBranch {
        step: String,
        method: SyncMethod,
        main_commit: String,
    },
    CheckStep {
        step: String,
        comparison_point: Option<String>,
        protected_paths: Vec<String>,
        looks_for_uncommitted_files: bool,
    },
    FoldCopy,
}
