use super::{FailedSync, UnreadyBranch};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BranchObstacle {
    NotReady(UnreadyBranch),
    NotSynchronized(FailedSync),
}
