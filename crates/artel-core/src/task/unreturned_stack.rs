use super::stack_commands_failure::StackCommandsFailure;
use super::stack_return::StackReturn;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct UnreturnedStack {
    pub(super) stack_return: StackReturn,
    pub(super) failure: StackCommandsFailure,
}
