use serde::{Deserialize, Serialize};

use crate::StackFate;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restoration {
    pub restored: String,
    pub saved_before_the_restore: String,
    pub saving_event: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<StackFate>,
}
