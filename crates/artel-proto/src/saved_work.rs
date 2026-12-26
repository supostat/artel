use serde::{Deserialize, Serialize};

use crate::UncommittedWork;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedWork {
    pub checkpoint: String,
    pub uncommitted: UncommittedWork,
}
