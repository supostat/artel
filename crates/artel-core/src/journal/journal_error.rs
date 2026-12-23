use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum JournalError {
    #[error("journal path {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("journal file {path}, line {line_number} is not an event: {source}")]
    MalformedLine {
        path: PathBuf,
        line_number: usize,
        #[source]
        source: serde_json::Error,
    },
    #[error("journal file {path} ends with a torn line")]
    TornLine { path: PathBuf },
    #[error("event {sequence_number} cannot be written as JSON: {source}")]
    UnwritableEvent {
        sequence_number: u64,
        #[source]
        source: serde_json::Error,
    },
    #[error("body reference {reference:?} points outside the body store")]
    BodyReferenceOutsideStore { reference: String },
}

impl JournalError {
    pub(super) fn io(path: &Path) -> impl FnOnce(io::Error) -> Self {
        move |source| Self::Io {
            path: path.to_owned(),
            source,
        }
    }
}
