use serde::{Deserialize, Serialize};

use crate::StackMoment;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ShownStack {
    NotSaved,
    Saving,
    Saved { moment: StackMoment },
    Restoring,
}
