use serde::{Deserialize, Serialize};

use crate::{InstructionDifference, PointState};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstructionsPoint {
    #[serde(flatten)]
    pub state: PointState,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out_of_the_copy: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub differences: Vec<InstructionDifference>,
}
