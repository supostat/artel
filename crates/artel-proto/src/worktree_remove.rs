use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorktreeRemove {
    pub project: String,
    pub task: u64,
    #[serde(default)]
    pub discard_uncommitted_changes: bool,
}
