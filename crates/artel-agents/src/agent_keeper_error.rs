use std::io;

#[derive(Debug, thiserror::Error)]
pub(crate) enum AgentKeeperError {
    #[error("the processes that the agent leaves behind could not be kept: {source}")]
    DescendantsNotKept {
        #[source]
        source: io::Error,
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
