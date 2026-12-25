use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchLag {
    pub main_commit: String,
    pub commits_behind: u64,
}
