use artel_proto::AttentionReason;
use jiff::Timestamp;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenAttention {
    pub(super) raised_by: u64,
    pub(super) reason: AttentionReason,
    pub(super) raised_at: Timestamp,
}

impl OpenAttention {
    pub fn raised_by(&self) -> u64 {
        self.raised_by
    }

    pub fn reason(&self) -> AttentionReason {
        self.reason
    }
}
