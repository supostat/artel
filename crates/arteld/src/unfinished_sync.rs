#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnfinishedSync {
    pub started_by_event: u64,
    pub after_event: u64,
}
