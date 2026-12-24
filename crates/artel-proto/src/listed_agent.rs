use serde::{Deserialize, Serialize};

use crate::{AgentReach, KnownCapabilities};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedAgent {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(flatten)]
    pub reach: AgentReach,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<KnownCapabilities>,
}
