use std::ops::Not;

use serde::{Deserialize, Serialize};

use crate::{
    RemovedCopy, SavedWork, ShownBranch, ShownCopy, ShownRefusal, ShownStack, ShownStep,
    TaskOutcome, WrittenRemark,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownTask {
    pub project: String,
    pub task: u64,
    pub title: String,
    pub workflow: String,
    #[serde(default, skip_serializing_if = "Not::not")]
    pub paused: bool,
    #[serde(default, skip_serializing_if = "Not::not")]
    pub skipped_after_the_pause: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<TaskOutcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub continues: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_work: Option<SavedWork>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub continued_by: Option<u64>,
    pub last_turn: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy: Option<ShownCopy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_copy: Option<RemovedCopy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<ShownStack>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<ShownBranch>,
    pub steps: Vec<ShownStep>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refusals: Vec<ShownRefusal>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remarks: Vec<WrittenRemark>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stalled: Option<String>,
    #[serde(default, skip_serializing_if = "Not::not")]
    pub waits_for_an_answer_about_files: bool,
    #[serde(default, skip_serializing_if = "Not::not")]
    pub waits_for_an_answer_about_the_journal: bool,
    #[serde(default, skip_serializing_if = "Not::not")]
    pub waits_for_an_answer_about_processes: bool,
}
