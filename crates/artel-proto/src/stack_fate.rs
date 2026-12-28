use serde::{Deserialize, Serialize};

use crate::{ReasonToLeaveTheStack, StackMoment};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "fate", rename_all = "snake_case")]
pub enum StackFate {
    Returning { to: StackMoment },
    LeftAsItWas { reason: ReasonToLeaveTheStack },
}
