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
    #[error("journal file {path} cannot be read")]
    Unreadable { path: PathBuf },
    #[error("event {sequence_number} cannot be written as JSON: {source}")]
    UnwritableEvent {
        sequence_number: u64,
        #[source]
        source: serde_json::Error,
    },
    #[error("event {last} of project `{project}` leaves no number for the next event")]
    NoNumberIsLeft { project: String, last: u64 },
    #[error("body reference {reference:?} points outside the body store")]
    BodyReferenceOutsideStore { reference: String },
    #[error("the text {reference} is not known to the journal")]
    UnknownText { reference: String },
    #[error("the text of event {sequence_number} is not the one arteld wrote to {reference}")]
    ForeignText {
        reference: String,
        sequence_number: u64,
    },
}

impl JournalError {
    pub(super) fn io(path: &Path) -> impl FnOnce(io::Error) -> Self {
        move |source| Self::Io {
            path: path.to_owned(),
            source,
        }
    }
}
