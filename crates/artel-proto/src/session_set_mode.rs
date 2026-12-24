use serde::{Deserialize, Serialize};

use crate::StepMode;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionSetMode {
    pub project: String,
    pub task: u64,
    pub mode: StepMode,
}
