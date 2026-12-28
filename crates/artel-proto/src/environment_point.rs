use serde::{Deserialize, Serialize};

use crate::{MentionedVariable, PointState, ReasonNotChecked};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvironmentPoint {
    #[serde(flatten)]
    pub state: PointState,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passed: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub named_but_not_set: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_passed: Vec<MentionedVariable>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub may_be_needed: Vec<String>,
}

impl EnvironmentPoint {
    pub(crate) fn of_a_report_without_the_point() -> Self {
        Self {
            state: PointState::NotChecked {
                reason: ReasonNotChecked::ReportWithoutThePoint,
            },
            passed: Vec::new(),
            named_but_not_set: Vec::new(),
            not_passed: Vec::new(),
            may_be_needed: Vec::new(),
        }
    }
}
