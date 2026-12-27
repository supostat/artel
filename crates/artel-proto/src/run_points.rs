use serde::{Deserialize, Serialize};

use crate::{IsolationPoint, PointState};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunPoints {
    pub timing: PointState,
    pub repeatability: PointState,
    pub isolation: IsolationPoint,
}

impl RunPoints {
    pub fn have_a_problem(&self) -> bool {
        [self.timing, self.repeatability, self.isolation.state].contains(&PointState::Problem)
    }
}
