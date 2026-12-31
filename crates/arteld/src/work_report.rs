use artel_agents::SessionEvent;
use artel_core::daemon_record::KeeperNote;
use artel_proto::{CheckedBranch, RestorePoint, SyncMethod, TaskAddress};
use artel_worktree::SyncOutcome;
use jiff::Timestamp;

use crate::checked_step::CheckedStep;
use crate::command_purpose::CommandPurpose;
use crate::copy_preparation::CopyPreparation;
use crate::copy_removal::CopyRemoval;
use crate::finished_command::FinishedCommand;
use crate::finished_copy_script::FinishedCopyScript;
use crate::saved_checkpoint::SavedCheckpoint;
use crate::session_engagement::SessionEngagement;

pub struct WorkReport {
    pub task: TaskAddress,
    pub news: WorkNews,
}

pub enum WorkNews {
    CopyPrepared(CopyPreparation),
    CopyFolded(FinishedCopyScript),
    CopyRemovalFinished(CopyRemoval),
    SessionEngaged {
        session: u64,
        engagement: SessionEngagement,
    },
    CheckpointSaved {
        turn: u64,
        saved_checkpoint: Result<SavedCheckpoint, String>,
    },
    CommandStarted {
        command_list: u64,
        purpose: CommandPurpose,
        command: String,
        pid: u32,
        started_at: Option<Timestamp>,
    },
    CommandFinished {
        command_list: u64,
        purpose: CommandPurpose,
        finished_command: FinishedCommand,
    },
    CommandListFinished {
        command_list: u64,
        purpose: CommandPurpose,
        passed: bool,
    },
    BranchChecked {
        after_event: u64,
        checked_branch: Result<CheckedBranch, String>,
    },
    BranchSyncStarted {
        method: SyncMethod,
        main_commit: String,
        after_event: u64,
        pid: u32,
        started_at: Option<Timestamp>,
    },
    BranchSyncFinished(Result<SyncOutcome, String>),
    StepChecked {
        after_event: u64,
        checked_step: Result<CheckedStep, String>,
    },
    PreviousFilesKept {
        restore: u64,
        commit: String,
    },
    FilesReturned {
        restore: u64,
        to: RestorePoint,
        returned: Result<(), String>,
    },
    ProviderPauseWaitedOut {
        until: Timestamp,
    },
    FromSession {
        session: u64,
        event: SessionEvent,
    },
    KeeperLost(KeeperNote),
}
