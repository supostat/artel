use serde::{Deserialize, Serialize};

use crate::CheckedCopy;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedTest {
    pub name: String,
    pub copies: Vec<CheckedCopy>,
}
