use serde::{Deserialize, Serialize};

use crate::{ShownBranch, ShownCopy, ShownStep, TaskOutcome};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownTask {
    pub project: String,
    pub task: u64,
    pub title: String,
    pub workflow: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<TaskOutcome>,
    pub last_turn: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy: Option<ShownCopy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<ShownBranch>,
    pub steps: Vec<ShownStep>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stalled: Option<String>,
}
