use serde::{Deserialize, Serialize};

use crate::SyncMethod;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncPolicy {
    Rebase,
    Merge,
    Ask,
}

impl SyncPolicy {
    pub fn method(self) -> Option<SyncMethod> {
        match self {
            Self::Rebase => Some(SyncMethod::Rebase),
            Self::Merge => Some(SyncMethod::Merge),
            Self::Ask => None,
        }
    }
}
