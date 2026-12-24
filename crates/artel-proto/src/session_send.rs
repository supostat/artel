use serde::{Deserialize, Serialize};

use crate::MessageDelivery;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionSend {
    pub project: String,
    pub task: u64,
    pub text: String,
    pub delivery: MessageDelivery,
}
