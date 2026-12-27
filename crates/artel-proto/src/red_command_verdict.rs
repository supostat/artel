use serde::{Deserialize, Serialize};

use crate::CheckedCopy;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum RedCommandVerdict {
    UnstableCommand { red_copy: CheckedCopy },
    UnstableTests,
    AlwaysRed,
}
