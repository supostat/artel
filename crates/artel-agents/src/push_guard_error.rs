use std::io;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum PushGuardError {
    #[error("git could not be started: {source}")]
    GitNotStarted {
        #[source]
        source: io::Error,
    },
    #[error("remotes of {directory} could not be listed: {output}")]
    RemotesNotListed { directory: PathBuf, output: String },
}
