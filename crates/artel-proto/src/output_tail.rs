use serde::{Deserialize, Serialize};

use crate::CheckedCopy;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputTail {
    pub copy: CheckedCopy,
    pub text: String,
}
