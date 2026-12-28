use serde::{Deserialize, Serialize};

use crate::{Approval, StepMode};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskStep {
    pub id: String,
    pub instruction: String,
    pub mode: StepMode,
    pub role: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub when: Vec<String>,
    pub gate: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quick: Vec<String>,
    #[serde(rename = "approve", skip_serializing_if = "Option::is_none")]
    pub approval: Option<Approval>,
    pub return_step: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_returns: Option<u32>,
    pub max_attempts: u32,
    #[serde(rename = "timeout", skip_serializing_if = "Option::is_none")]
    pub gate_timeout_milliseconds: Option<u64>,
}
