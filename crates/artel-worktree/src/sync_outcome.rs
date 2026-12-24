use super::UndoneSync;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncOutcome {
    Synchronized { commit: String },
    Undone(UndoneSync),
    Stopped,
}
