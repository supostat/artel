use artel_proto::BodyReference;

use super::FailedCommand;
use super::stack_commands_failure::StackCommandsFailure;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum StackReturnStage {
    SavingTheStack {
        failed_command: Option<FailedCommand>,
    },
    AtUnsavedStack(StackCommandsFailure),
    ReturningTheFiles {
        is_to_stop_after_them: bool,
    },
    AtUnreturnedFiles {
        failure: Option<BodyReference>,
    },
    ReturningTheStack {
        failed_command: Option<FailedCommand>,
    },
    BeingCancelled,
}

impl StackReturnStage {
    pub(super) const SAVING_FROM_THE_FIRST_COMMAND: Self = Self::SavingTheStack {
        failed_command: None,
    };
    pub(super) const RETURNING_THE_FILES: Self = Self::ReturningTheFiles {
        is_to_stop_after_them: false,
    };
    pub(super) const RETURNING_THE_STACK_FROM_THE_FIRST_COMMAND: Self = Self::ReturningTheStack {
        failed_command: None,
    };

    pub(super) fn waits_for_the_human(&self) -> bool {
        matches!(
            self,
            Self::AtUnsavedStack(_) | Self::AtUnreturnedFiles { .. }
        )
    }
}
