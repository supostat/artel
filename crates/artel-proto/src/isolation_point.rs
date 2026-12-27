use serde::{Deserialize, Serialize};

use crate::{FixedStackName, PointState};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IsolationPoint {
    #[serde(flatten)]
    pub state: PointState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack_name: Option<FixedStackName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup_that_passes_only_alone: Option<String>,
}
