use artel_proto::RestorePoint;

use super::SavedStackState;
use super::stack_return_stage::StackReturnStage;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StackReturn {
    pub(super) number: u64,
    pub(super) to: RestorePoint,
    pub(super) state: SavedStackState,
    pub(super) previous_files: Option<String>,
    pub(super) stage: StackReturnStage,
}
