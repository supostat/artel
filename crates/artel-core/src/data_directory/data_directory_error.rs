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
    #[error("the answer of git {arguments} in {directory} is not understood")]
    GitAnswerNotUnderstood {
        arguments: String,
        directory: PathBuf,
    },
    #[error("{path} changed while it was being recorded: try again")]
    ChangedWhileRecorded { path: PathBuf },
    #[error(
        "arteld cannot look into the directory {path}: \
         make it readable, then look at `artel attention list` again"
    )]
    ClosedDirectory { path: PathBuf },
    #[error("{path} was not readable when it was accepted, so there is nothing to put back")]
    NothingToPutBack { path: PathBuf },
    #[error("the content of {path} kept in git is not the accepted one")]
    KeptContentIsForeign { path: PathBuf },
    #[error("git does not keep the content of {path}")]
    KeptContentIsMissing { path: PathBuf },
    #[error("revision {revision} with the accepted files is lost: {source}")]
    AcceptedFilesAreLost {
        revision: String,
        #[source]
        source: Box<DataDirectoryError>,
    },
    #[error("the files that git keeps in revision {revision} are not the accepted ones")]
    KeptFilesAreForeign { revision: String },
    #[error("the accepted text of {file} is lost: {source}")]
    AcceptedSharedConfigIsLost {
        file: PathBuf,
        #[source]
        source: Box<DataDirectoryError>,
    },
    #[error("project name {name:?} is not a single directory name")]
    InvalidProjectName { name: String },
}

impl DataDirectoryError {
    pub(crate) fn io(path: &Path) -> impl FnOnce(io::Error) -> Self {
        move |source| Self::Io {
            path: path.to_owned(),
            source,
        }
    }
}
