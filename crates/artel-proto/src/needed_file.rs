use serde::{Deserialize, Serialize};

use crate::NeedOfAFile;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeededFile {
    pub path: String,
    pub need: NeedOfAFile,
}
