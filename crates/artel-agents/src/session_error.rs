pub(crate) const KEEPER_WAS_KILLED: &str = "the keeper of the agent was killed";

#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("agent did not open a session at `{stage}`: {failure}")]
    NotOpened {
        stage: &'static str,
        failure: String,
        printed: String,
    },
    #[error("{reason}")]
    KeeperGaveUp { reason: String },
    #[error("{KEEPER_WAS_KILLED}")]
    KeeperLost { printed: String },
    #[error("turn {turn} is still in progress")]
    TurnInProgress { turn: u64 },
    #[error("connection with the agent is closed: {reason}")]
    ConnectionClosed { reason: String },
    #[error("permission request `{request}` is not open")]
    PermissionRequestNotOpen { request: String },
}
