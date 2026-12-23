use super::AgentRejection;

#[derive(Debug, thiserror::Error)]
pub enum RouterError {
    #[error("role `{role}` is not declared")]
    UnknownRole { role: String },
    #[error("no agent of role `{role}` could be engaged")]
    NoAgentEngaged {
        role: String,
        rejections: Vec<AgentRejection>,
    },
}
