use serde::{Deserialize, Serialize};

use crate::{CopiesPoint, IsolationPoint, PointState, RepeatabilityPoint, TimingPoint};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunPoints {
    #[serde(default = "CopiesPoint::of_a_report_without_the_point")]
    pub copies: CopiesPoint,
    pub timing: TimingPoint,
    pub repeatability: RepeatabilityPoint,
    pub isolation: IsolationPoint,
}

impl RunPoints {
    pub fn have_a_problem(&self) -> bool {
        [
            self.copies.state,
            self.timing.state,
            self.repeatability.state,
            self.isolation.state,
        ]
        .contains(&PointState::Problem)
    }
}
