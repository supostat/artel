use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum DataDirectoryError {
    #[error("data directory path {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("git could not be started: {source}")]
    GitNotStarted {
        #[source]
        source: io::Error,
    },
    #[error("git {arguments} failed in {directory}: {output}")]
    GitFailed {
        arguments: String,
        directory: PathBuf,
        output: String,
    },
    #[error("project name {name:?} is not a single directory name")]
    InvalidProjectName { name: String },
}

impl DataDirectoryError {
    pub(super) fn io(path: &Path) -> impl FnOnce(io::Error) -> Self {
        move |source| Self::Io {
            path: path.to_owned(),
            source,
        }
    }
}
