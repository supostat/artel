use super::attention_subject::AttentionSubject;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct OpenAttention {
    pub(super) raised_by: u64,
    pub(super) subject: AttentionSubject,
}
