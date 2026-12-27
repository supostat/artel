use serde::{Deserialize, Serialize};

use crate::StackNamePlace;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixedStackName {
    pub name: String,
    pub place: StackNamePlace,
}
