use serde::{Deserialize, Serialize};

use crate::{NeededFile, PointState};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesOutsideGitPoint {
    #[serde(flatten)]
    pub state: PointState,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needed: Vec<NeededFile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out_of_the_copy: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secrets: Vec<String>,
}
