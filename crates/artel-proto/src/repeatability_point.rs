use serde::{Deserialize, Serialize};

use crate::{PointState, RedCommand};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepeatabilityPoint {
    #[serde(flatten)]
    pub state: PointState,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub red_commands: Vec<RedCommand>,
}
