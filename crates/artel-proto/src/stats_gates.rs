use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatsGates {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only_project: Option<String>,
}
