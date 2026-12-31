use std::io;
use std::path::{Path, PathBuf};

use artel_agents::harness_tools::BridgeError;
use artel_core::daemon_record::{DaemonRecordError, NICENESS_ADDED_BY_ARTELD};
use artel_core::data_directory::DataDirectoryError;
use artel_core::journal::JournalError;
use artel_core::settings::SettingsError;
use artel_core::task::TaskCommandRefusal;
use artel_core::visible_line::visible_path;
use artel_proto::{ResponseError, TaskAddress};
use artel_worktree::{CopyError, CopySettingsError};
use thiserror::Error;

use crate::answer_refusal::AnswerRefusal;

#[derive(Debug, Error)]
pub enum DaemonError {
    #[error("HOME is not set: the default places of the config and of the data are unknown")]
    HomeNotSet,
    #[error(transparent)]
    Settings(#[from] SettingsError),
    #[error(transparent)]
    DataDirectory(#[from] DataDirectoryError),
    #[error(transparent)]
    DaemonRecord(#[from] DaemonRecordError),
    #[error(transparent)]
    Journal(#[from] JournalError),
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("signal handlers cannot be installed: {source}")]
    SignalsNotHeard {
        #[source]
        source: io::Error,
    },
    #[error(
        "arteld could not lower its priority, which tells everything it starts from you: {source}"
    )]
    PriorityNotLowered {
        #[source]
        source: io::Error,
    },
    #[error(
        "arteld was started with niceness {niceness_at_the_start} and could raise it only to \
         {reached}, but everything it starts is told from you by {NICENESS_ADDED_BY_ARTELD} more: \
         start arteld from a terminal with the usual priority"
    )]
    PriorityAlreadyTooLow {
        niceness_at_the_start: i32,
        reached: i32,
    },
    #[error("another arteld already serves this data directory: {lock_file} is locked")]
    AnotherDaemonRuns { lock_file: PathBuf },
    #[error(
        "socket path {socket} takes {length} bytes, the system allows {limit}: choose a shorter data_dir"
    )]
    SocketPathTooLong {
        socket: PathBuf,
        length: usize,
        limit: usize,
    },
    #[error(
        "arteld cannot find its own program, which keeps the agents and serves them the harness tools: {source}"
    )]
    OwnProgramUnknown {
        #[source]
        source: io::Error,
    },
    #[error("tool socket path {socket} is not valid UTF-8: an agent cannot be given it")]
    ToolSocketPathNotUnicode { socket: PathBuf },
    #[error(transparent)]
    ToolBridge(#[from] BridgeError),
    #[error("{file} is not valid TOML: {source}")]
    SharedConfigSyntax {
        file: PathBuf,
        #[source]
        source: toml_edit::TomlError,
    },
    #[error("{file}: `projects` is not a table, a project cannot be added to it")]
    ProjectsAreNotATable { file: PathBuf },
    #[error(
        "by the shared config the data directory is {}, but arteld keeps its data in {}: \
         put `data_dir` back, or, if you chose the new directory yourself, remove {} \
         and start arteld again",
        visible_path(.configured),
        visible_path(.kept),
        visible_path(.record)
    )]
    AnotherDataDirectory {
        configured: PathBuf,
        kept: PathBuf,
        record: PathBuf,
    },
    #[error(
        "by the shared config the data directory is now {}, but this arteld serves {} \
         and does not change its data directory",
        visible_path(.configured),
        visible_path(.served)
    )]
    DataDirectoryMoved {
        configured: PathBuf,
        served: PathBuf,
    },
    #[error("the journal of project `{project}` is not open")]
    JournalNotOpen { project: String },
    #[error("no settings are accepted yet")]
    NothingIsAccepted,
    #[error("project `{project}` is not registered")]
    UnknownProject { project: String },
    #[error("there is no task {task}")]
    NoSuchTask { task: TaskAddress },
    #[error("the title of a task is empty")]
    EmptyTitle,
    #[error(transparent)]
    TaskCommand(#[from] TaskCommandRefusal),
    #[error("the journal of project `{project}`: {refusal}")]
    JournalAnswer {
        project: String,
        #[source]
        refusal: AnswerRefusal,
    },
    #[error("the settings: {refusal}")]
    SettingsAnswer {
        #[source]
        refusal: AnswerRefusal,
    },
    #[error("the processes: {refusal}")]
    ProcessesAnswer {
        #[source]
        refusal: AnswerRefusal,
    },
    #[error("the shared config waits for your answer: look at it with `artel attention list`")]
    SharedConfigWaitsForAnAnswer,
    #[error(
        "project `{project}` starts no new work until you answer about the changed files with \
         settings: look at them with `artel attention list`"
    )]
    ProjectWaitsForAnAnswerAboutFiles { project: String },
    #[error(
        "project `{project}` starts no new work until you answer about its journal, which arteld \
         cannot verify: look at it with `artel attention list`"
    )]
    ProjectWaitsForAnAnswerAboutTheJournal { project: String },
    #[error(
        "project `{project}` starts no new work until you answer about the processes of an agent \
         whose keeper was killed: look at them with `artel attention list`"
    )]
    ProjectWaitsForAnAnswerAboutProcesses { project: String },
    #[error("config of the project: {0}")]
    CopySettings(#[from] CopySettingsError),
    #[error(transparent)]
    Copy(#[from] CopyError),
    #[error("task {task} has no working copy")]
    NoWorkingCopy { task: TaskAddress },
    #[error("task {task} runs a turn, a gate or a script of its copy now: stop it or wait")]
    TaskIsBusy { task: TaskAddress },
    #[error(
        "task {task} is busy: the term of its working copy is over and the copy is being removed, \
         try again after that"
    )]
    CopyIsBeingRemoved { task: TaskAddress },
    #[error("path {file} of the plan is not absolute")]
    StepPlanPathNotAbsolute { file: PathBuf },
    #[error(
        "step `{step}` runs its gate or its quick check now and cannot be changed: \
         stop it with `artel task stop {task}` or wait, then pass the plan again"
    )]
    StepRunsItsCheck { step: String, task: TaskAddress },
    #[error("the text of a message is empty")]
    EmptyMessage,
    #[error("task {task} is not closed: its working copy is still in use")]
    CopyOfOpenTask { task: TaskAddress },
    #[error(
        "the working copy of task {task} holds uncommitted changes: \
         confirm that they may be discarded with the copy"
    )]
    CopyHoldsUncommittedChanges { task: TaskAddress },
    #[error("branch {branch} belongs to task {task}, which is not closed")]
    BranchOfOpenTask { branch: String, task: TaskAddress },
    #[error(
        "the last task on branch {branch}, {task}, was abandoned, its changes were never accepted: \
         reopen task {task}, a task created anew would take them for accepted ones"
    )]
    BranchOfAbandonedTask { branch: String, task: TaskAddress },
    #[error("task {task} is not closed: only a closed task can be reopened")]
    ReopeningOfOpenTask { task: TaskAddress },
    #[error("task {task} is continued by task {next_task}: go on with that one")]
    TaskAlreadyContinued {
        task: TaskAddress,
        next_task: TaskAddress,
    },
    #[error("task {task} has no branch to go on with: it was closed before its copy was created")]
    TaskWithoutBranch { task: TaskAddress },
    #[error(
        "task {task} has no remarks: say what the next task is to work on with \
         `artel review remark {task} TEXT`, then reopen it"
    )]
    NoRemarksToWorkOn { task: TaskAddress },
    #[error(
        "the files of task {task} cannot be carried over to a new one: {obstacle}. \
         Put the working copy right or confirm that its changes may be left behind"
    )]
    WorkNotCarriedOver {
        task: TaskAddress,
        #[source]
        obstacle: CopyError,
    },
    #[error(
        "the uncommitted changes of task {task} cannot be brought back: {obstacle}. \
         Reopen the task with `--discard-changes` to go on without them"
    )]
    SavedWorkNotBroughtBack {
        task: TaskAddress,
        #[source]
        obstacle: CopyError,
    },
    #[error("a remark names line {line} without the file the line is in")]
    RemarkLineWithoutFile { line: u32 },
    #[error("the restore point before turn {turn} of task {task} could not be saved: {failure}")]
    CheckpointNotSaved {
        task: TaskAddress,
        turn: u64,
        failure: String,
    },
    #[error(
        "the end of the step of task {task} could not be compared with the accepted state: {failure}"
    )]
    StepNotChecked { task: TaskAddress, failure: String },
    #[error("the branch of task {task} could not be checked: {failure}")]
    BranchNotChecked { task: TaskAddress, failure: String },
    #[error(
        "the branch of task {task} could not be brought up to date with the main branch: {failure}"
    )]
    BranchNotSynchronized { task: TaskAddress, failure: String },
    #[error("project `{project}` has no readiness report yet: run `artel project check {project}`")]
    NoReadinessReport { project: String },
    #[error("no readiness check of project `{project}` runs now")]
    NoRunningReadinessCheck { project: String },
    #[error(
        "the last readiness check of project `{project}` is being cleared away: \
         its commands end and its working copies are removed, try again after that"
    )]
    ReadinessCheckIsEnding { project: String },
    #[error("a draft cannot be made from config.toml of the project: {source}")]
    ConfigWithoutADraft {
        #[source]
        source: toml_edit::TomlError,
    },
    #[error("an event cannot be written as a frame of the operator channel: {source}")]
    UnwritableFrame {
        #[source]
        source: serde_json::Error,
    },
}

impl DaemonError {
    pub fn io(path: &Path) -> impl FnOnce(io::Error) -> Self {
        move |source| Self::Io {
            path: path.to_owned(),
            source,
        }
    }

    pub fn priority_not_lowered(errno: rustix::io::Errno) -> Self {
        Self::PriorityNotLowered {
            source: errno.into(),
        }
    }

    fn is_caused_by_the_settings_of_the_user(&self) -> bool {
        matches!(
            self,
            Self::Settings(_)
                | Self::DataDirectory(
                    DataDirectoryError::InvalidProjectName { .. }
                        | DataDirectoryError::ClosedDirectory { .. }
                        | DataDirectoryError::NothingToPutBack { .. }
                        | DataDirectoryError::KeptContentIsForeign { .. }
                )
                | Self::SharedConfigSyntax { .. }
                | Self::ProjectsAreNotATable { .. }
                | Self::DataDirectoryMoved { .. }
                | Self::UnknownProject { .. }
                | Self::NoSuchTask { .. }
                | Self::EmptyTitle
                | Self::TaskCommand(_)
                | Self::JournalAnswer { .. }
                | Self::SettingsAnswer { .. }
                | Self::ProcessesAnswer { .. }
                | Self::SharedConfigWaitsForAnAnswer
                | Self::ProjectWaitsForAnAnswerAboutFiles { .. }
                | Self::ProjectWaitsForAnAnswerAboutTheJournal { .. }
                | Self::ProjectWaitsForAnAnswerAboutProcesses { .. }
                | Self::CopySettings(_)
                | Self::Copy(
                    CopyError::CheckpointNotFound { .. }
                        | CopyError::NoSuchLocalBranch { .. }
                        | CopyError::MainBranchNotForTasks { .. }
                        | CopyError::BranchOpenElsewhere { .. }
                )
                | Self::BranchOfOpenTask { .. }
                | Self::BranchOfAbandonedTask { .. }
                | Self::ReopeningOfOpenTask { .. }
                | Self::TaskAlreadyContinued { .. }
                | Self::TaskWithoutBranch { .. }
                | Self::NoRemarksToWorkOn { .. }
                | Self::WorkNotCarriedOver { .. }
                | Self::SavedWorkNotBroughtBack { .. }
                | Self::NoWorkingCopy { .. }
                | Self::TaskIsBusy { .. }
                | Self::CopyIsBeingRemoved { .. }
                | Self::StepPlanPathNotAbsolute { .. }
                | Self::StepRunsItsCheck { .. }
                | Self::RemarkLineWithoutFile { .. }
                | Self::EmptyMessage
                | Self::CopyOfOpenTask { .. }
                | Self::CopyHoldsUncommittedChanges { .. }
                | Self::NoReadinessReport { .. }
                | Self::NoRunningReadinessCheck { .. }
                | Self::ReadinessCheckIsEnding { .. }
        )
    }
}

impl From<DaemonError> for ResponseError {
    fn from(error: DaemonError) -> Self {
        if error.is_caused_by_the_settings_of_the_user() {
            Self::refused(error.to_string())
        } else {
            Self::internal_error(error.to_string())
        }
    }
}
