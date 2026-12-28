use serde::{Deserialize, Serialize};

use crate::ConditionState;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownCondition {
    pub commands: Vec<String>,
    pub state: ConditionState,
}
