use std::io;

use artel_core::daemon_record::DaemonRecordError;

#[derive(Debug, thiserror::Error)]
pub(crate) enum AgentKeeperError {
    #[error("the processes that the agent leaves behind could not be kept: {source}")]
    DescendantsNotKept {
        #[source]
        source: io::Error,
    },
    #[error("the start time of the keeper of the agent could not be read")]
    StartTimeUnknown,
    #[error("the keeper of the agent could not note itself: {source}")]
    NoteNotWritten {
        #[source]
        source: DaemonRecordError,
    },
    #[error("program `{program}` could not be started: {source}")]
    AgentNotStarted {
        program: String,
        #[source]
        source: io::Error,
    },
    #[error("the keeper of the agent could not step aside: {source}")]
    NotAside {
        #[source]
        source: io::Error,
    },
}
