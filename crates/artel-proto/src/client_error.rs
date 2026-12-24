use std::io;
use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ClientError {
    #[error("arteld is not running: nothing listens on {socket}")]
    DaemonNotRunning { socket: PathBuf },
    #[error("operator channel: {0}")]
    Io(#[from] io::Error),
    #[error("arteld closed the connection")]
    ConnectionClosed,
    #[error("arteld refused: {message}")]
    Refused { message: String },
    #[error("a frame of the operator channel is not valid JSON-RPC: {0}")]
    MalformedFrame(#[from] serde_json::Error),
    #[error("arteld sent a frame nobody asked for: {line}")]
    UnexpectedFrame { line: String },
}
