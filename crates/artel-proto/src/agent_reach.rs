use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AgentReach {
    Acp {
        command: Vec<String>,
        env: Vec<String>,
    },
    Model {
        endpoint: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        key_env: Option<String>,
    },
}
