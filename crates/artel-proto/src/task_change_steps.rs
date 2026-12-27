use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskChangeSteps {
    pub project: String,
    pub task: u64,
    pub file: PathBuf,
    pub plan: String,
}
