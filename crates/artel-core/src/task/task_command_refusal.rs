use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TaskCommandRefusal {
    #[error("task {task} is closed")]
    TaskClosed { task: u64 },
    #[error("task {task} does not wait for a ready signal now")]
    NotAwaitingReadySignal { task: u64 },
    #[error("task {task} has no step under review now")]
    NoStepUnderReview { task: u64 },
    #[error("task {task} has no open ceiling decision with number {attention}")]
    NoSuchCeilingDecision { task: u64, attention: u64 },
}
