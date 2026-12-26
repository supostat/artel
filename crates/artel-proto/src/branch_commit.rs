use std::ops::Not;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchCommit {
    pub commit: String,
    pub author: String,
    pub subject: String,
    #[serde(default, skip_serializing_if = "Not::not")]
    pub earlier: bool,
}
