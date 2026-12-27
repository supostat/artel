use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunningReadinessCheck {
    pub started_by_event: u64,
    pub was_already_running: bool,
}
