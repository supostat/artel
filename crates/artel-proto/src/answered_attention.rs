use serde::{Deserialize, Serialize};

use crate::ListedTask;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AnsweredAttention {
    AboutATask(ListedTask),
    WithRejectedFiles { rejected: String },
    Recorded,
}
