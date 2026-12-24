use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventsSubscribe {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only_project: Option<String>,
    #[serde(default)]
    pub last_seen_sequence_numbers: BTreeMap<String, u64>,
}
