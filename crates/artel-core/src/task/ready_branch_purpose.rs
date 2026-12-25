#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadyBranchPurpose {
    EndOfTheTask,
    SyncWithTheMainBranch,
}
