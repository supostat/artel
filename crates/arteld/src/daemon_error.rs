use std::io;
use std::path::{Path, PathBuf};

use artel_core::data_directory::DataDirectoryError;
use artel_core::journal::JournalError;
use artel_core::settings::SettingsError;
use artel_proto::ResponseError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DaemonError {
    #[error("HOME is not set: the default places of the config and of the data are unknown")]
    HomeNotSet,
    #[error(transparent)]
    Settings(#[from] SettingsError),
    #[error(transparent)]
    DataDirectory(#[from] DataDirectoryError),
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
    #[error("another arteld already serves this data directory: {lock_file} is locked")]
    AnotherDaemonRuns { lock_file: PathBuf },
    #[error(
        "operator socket path {socket} takes {length} bytes, the system allows {limit}: choose a shorter data_dir"
    )]
    SocketPathTooLong {
        socket: PathBuf,
        length: usize,
        limit: usize,
    },
    #[error("{file} is not valid TOML: {source}")]
    SharedConfigSyntax {
        file: PathBuf,
        #[source]
        source: toml_edit::TomlError,
    },
    #[error("{file}: `projects` is not a table, a project cannot be added to it")]
    ProjectsAreNotATable { file: PathBuf },
    #[error(
        "data_dir in the shared config now names {configured}, this daemon serves {served}: restart arteld"
    )]
    DataDirectoryMoved {
        configured: PathBuf,
        served: PathBuf,
    },
    #[error("the journal of project `{project}` is not open")]
    JournalNotOpen { project: String },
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

    fn is_caused_by_the_settings_of_the_user(&self) -> bool {
        matches!(
            self,
            Self::Settings(_)
                | Self::DataDirectory(DataDirectoryError::InvalidProjectName { .. })
                | Self::SharedConfigSyntax { .. }
                | Self::ProjectsAreNotATable { .. }
                | Self::DataDirectoryMoved { .. }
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
