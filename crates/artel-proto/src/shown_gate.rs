use serde::{Deserialize, Serialize};

use crate::GateState;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownGate {
    pub commands: Vec<String>,
    pub state: GateState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attempt: Option<u64>,
}
