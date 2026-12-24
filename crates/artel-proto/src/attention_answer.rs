use serde::{Deserialize, Serialize};

use crate::ChosenAnswer;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttentionAnswer {
    pub project: String,
    pub task: u64,
    pub attention: u64,
    pub answer: ChosenAnswer,
}
