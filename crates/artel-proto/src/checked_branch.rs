use serde::{Deserialize, Serialize};

use crate::{BranchCommit, BranchLag};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckedBranch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unfinished_operation: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uncommitted: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commits: Vec<BranchCommit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lag: Option<BranchLag>,
}
