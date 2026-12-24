use super::{BranchCommit, UnfinishedOperation};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchState {
    pub current_branch: Option<String>,
    pub unfinished_operation: Option<UnfinishedOperation>,
    pub uncommitted_files: Vec<String>,
    pub commits: Vec<BranchCommit>,
}
