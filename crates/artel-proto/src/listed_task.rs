use std::ops::Not;

use serde::{Deserialize, Serialize};

use crate::TaskOutcome;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedTask {
    pub project: String,
    pub task: u64,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    #[serde(default, skip_serializing_if = "Not::not")]
    pub paused: bool,
    #[serde(default, skip_serializing_if = "Not::not")]
    pub skipped_after_the_pause: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<TaskOutcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub continues: Option<u64>,
}
