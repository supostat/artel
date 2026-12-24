use serde::{Deserialize, Serialize};

use crate::RestorePoint;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskRestore {
    pub project: String,
    pub task: u64,
    pub to: RestorePoint,
}
