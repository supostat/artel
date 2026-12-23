use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventKind {
    JournalRepaired {
        file: String,
        dropped_bytes: u64,
    },
    AgentMessage,
    #[serde(other)]
    Unrecognized,
}
