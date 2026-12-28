use std::io;

#[derive(Debug, thiserror::Error)]
pub enum AgentProcessError {
    #[error("program `{program}` could not be started: {source}")]
    NotStarted {
        program: String,
        #[source]
        source: io::Error,
    },
    #[error("{reason}")]
    KeeperGaveUp { reason: String },
    #[error("start time of process {pid} could not be read, so the process was stopped")]
    StartTimeUnknown { pid: u32, printed: String },
}
