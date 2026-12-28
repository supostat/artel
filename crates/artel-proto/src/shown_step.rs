use serde::{Deserialize, Serialize};

use crate::{ShownCondition, ShownGate, StepMode, StepProgress};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownStep {
    pub id: String,
    pub mode: StepMode,
    pub role: String,
    pub progress: StepProgress,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gate: Option<ShownGate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<ShownCondition>,
}
