use serde::{Deserialize, Serialize};

use crate::{AttentionOption, AttentionReason};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedAttention {
    pub project: String,
    pub task: u64,
    pub number: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    pub reason: AttentionReason,
    pub question: String,
    pub options: Vec<AttentionOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recommended: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rationale: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}
