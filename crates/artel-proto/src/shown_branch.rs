use serde::{Deserialize, Serialize};

use crate::CheckedBranch;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownBranch {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_check: Option<CheckedBranch>,
}
