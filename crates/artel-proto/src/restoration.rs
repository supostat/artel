use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restoration {
    pub restored: String,
    pub saved_before_the_restore: String,
    pub saving_event: u64,
}
