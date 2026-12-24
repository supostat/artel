use std::io;
use std::path::PathBuf;

use artel_core::settings::SettingsError;
use artel_proto::ClientError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConsoleError {
    #[error("HOME is not set: the default places of the config and of the data are unknown")]
    HomeNotSet,
    #[error(transparent)]
    Settings(#[from] SettingsError),
    #[error(transparent)]
    Client(#[from] ClientError),
    #[error("project path {path}: {source}")]
    ProjectPath {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("an event cannot be printed: {0}")]
    UnprintableEvent(#[from] serde_json::Error),
    #[error("output: {0}")]
    Output(#[from] io::Error),
    #[error("the runtime of the command could not start: {source}")]
    RuntimeNotStarted {
        #[source]
        source: io::Error,
    },
}
