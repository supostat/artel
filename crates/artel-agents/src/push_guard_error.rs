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
    #[error("push addresses of the remote `{remote}` could not be read: {output}")]
    PushAddressesNotRead { remote: String, output: String },
}
