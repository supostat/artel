use serde::{Deserialize, Serialize};

use crate::{CommandKind, FoundCommand, PointState, UnreadableSource};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandsPoint {
    #[serde(flatten)]
    pub state: PointState,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gate: Vec<FoundCommand>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quick: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub setup: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<CommandKind>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unreadable: Vec<UnreadableSource>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub build_files_in_subdirectories: Vec<String>,
}
