use std::ops::Not;

use serde::{Deserialize, Serialize};

use crate::{CheckStage, CheckedCopy};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeasuredCommand {
    pub copy: CheckedCopy,
    pub stage: CheckStage,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(default, skip_serializing_if = "Not::not")]
    pub timed_out: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tests: Option<u64>,
    #[serde(rename = "duration")]
    pub duration_milliseconds: u64,
}

impl MeasuredCommand {
    pub fn is_green(&self) -> bool {
        self.exit_code == Some(0)
    }
}
