use serde::{Deserialize, Serialize};

use crate::ReasonNotChecked;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PointState {
    Ok,
    Problem,
    NotChecked { reason: ReasonNotChecked },
}
