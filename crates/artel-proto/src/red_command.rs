use serde::{Deserialize, Serialize};

use crate::{FailedTest, OutputTail, RedCommandVerdict};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedCommand {
    pub command: String,
    #[serde(flatten)]
    pub verdict: RedCommandVerdict,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed_tests: Vec<FailedTest>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub output_tails: Vec<OutputTail>,
}
