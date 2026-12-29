use std::io;
use std::path::PathBuf;

use artel_core::daemon_record::DaemonRecordError;
use artel_core::settings::SettingsError;
use artel_proto::ClientError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConsoleError {
    #[error("agent `{agent}` started this command: only the human operates artel")]
    StartedByAnAgent { agent: String },
    #[error("HOME is not set: the default places of the config and of the data are unknown")]
    HomeNotSet,
    #[error(transparent)]
    Settings(#[from] SettingsError),
    #[error(transparent)]
    DaemonRecord(#[from] DaemonRecordError),
    #[error(transparent)]
    Client(#[from] ClientError),
    #[error("project path {path}: {source}")]
    ProjectPath {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("file with the steps {path}: {source}")]
    StepPlanFile {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("an answer of arteld cannot be printed: {0}")]
    UnprintableAnswer(#[from] serde_json::Error),
    #[error("no restore point is named: pass --before-turn or --before-restore")]
    NoRestorePoint,
    #[error("no answer is given: pass --option or --text")]
    NoAnswer,
    #[error("the readiness check of `{project}` gave no report: {reason}")]
    CheckCancelled { project: String, reason: String },
    #[error("output: {0}")]
    Output(#[from] io::Error),
    #[error("the runtime of the command could not start: {source}")]
    RuntimeNotStarted {
        #[source]
        source: io::Error,
    },
}
