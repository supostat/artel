use jiff::Timestamp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordedClosing {
    pub by_event: u64,
    pub closed_at: Timestamp,
}
