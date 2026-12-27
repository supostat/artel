use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{QuickPoints, RunPoints};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadinessReport {
    pub finished_at: Timestamp,
    pub quick: QuickPoints,
    pub runs: RunPoints,
    pub draft: String,
}
