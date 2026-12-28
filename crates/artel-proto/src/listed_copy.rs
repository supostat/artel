use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::TaskOutcome;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedCopy {
    pub project: String,
    pub task: u64,
    pub directory: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub uncommitted_changes: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<TaskOutcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removal_date: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_because: Option<String>,
}
