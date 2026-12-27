use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasonNotChecked {
    NoCommands,
    StackNotDescribed,
    NoWorkingCopies,
    SetupFailed,
    ReportWithoutThePoint,
}
