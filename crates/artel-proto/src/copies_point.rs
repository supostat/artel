use serde::{Deserialize, Serialize};

use crate::{CopyProblem, PointState, ReasonNotChecked};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopiesPoint {
    #[serde(flatten)]
    pub state: PointState,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<CopyProblem>,
}

impl CopiesPoint {
    pub(crate) fn of_a_report_without_the_point() -> Self {
        Self {
            state: PointState::NotChecked {
                reason: ReasonNotChecked::NoWorkingCopies,
            },
            problems: Vec::new(),
        }
    }
}
