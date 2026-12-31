use super::{AgentProcessError, SessionError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchFailure {
    pub reason: String,
    pub printed: String,
}

impl From<AgentProcessError> for LaunchFailure {
    fn from(failure: AgentProcessError) -> Self {
        let reason = failure.to_string();
        let printed = match failure {
            AgentProcessError::StartTimeUnknown { printed, .. } => printed,
            AgentProcessError::NotStarted { .. } | AgentProcessError::KeeperGaveUp { .. } => {
                String::new()
            }
        };
        Self { reason, printed }
    }
}

impl From<SessionError> for LaunchFailure {
    fn from(failure: SessionError) -> Self {
        let reason = failure.to_string();
        let printed = match failure {
            SessionError::NotOpened { printed, .. } | SessionError::KeeperLost { printed } => {
                printed
            }
            SessionError::KeeperGaveUp { .. }
            | SessionError::TurnInProgress { .. }
            | SessionError::ConnectionClosed { .. }
            | SessionError::PermissionRequestNotOpen { .. } => String::new(),
        };
        Self { reason, printed }
    }
}
