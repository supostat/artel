use serde::{Deserialize, Serialize};

use crate::{AttentionOption, AttentionReason, AttentionSubject};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedAttention {
    #[serde(flatten)]
    pub subject: AttentionSubject,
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
