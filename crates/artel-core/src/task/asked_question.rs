use crate::attention::AgentQuestion;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AskedQuestion {
    pub(super) asked: u64,
    pub(super) question: AgentQuestion,
}
