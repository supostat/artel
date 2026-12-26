use serde::{Deserialize, Serialize};

use crate::{AcceptedWork, SavedWork};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContinuedTask {
    pub task: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_of_task: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_work: Option<SavedWork>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepted_work: Option<AcceptedWork>,
}

impl ContinuedTask {
    pub fn task_with_the_copy(&self) -> u64 {
        self.copy_of_task.unwrap_or(self.task)
    }
}
