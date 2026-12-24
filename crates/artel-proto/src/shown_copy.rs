use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownCopy {
    pub directory: String,
    pub branch: String,
    pub base: String,
}
