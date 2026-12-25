use std::ops::Not;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum FinishedSync {
    Synchronized {
        commit: String,
    },
    Undone {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        conflicting_files: Vec<String>,
        #[serde(default, skip_serializing_if = "Not::not")]
        timed_out: bool,
    },
    Stopped,
}
