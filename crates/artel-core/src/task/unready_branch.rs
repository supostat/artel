use artel_proto::{BranchLag, CheckedBranch};

use super::accepted_branch::AcceptedBranch;
use super::{MisplacedCopy, ReadyBranchPurpose};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadyBranch {
    pub branch_of_the_task: String,
    pub purpose: ReadyBranchPurpose,
    pub misplaced_copy: Option<MisplacedCopy>,
    pub unfinished_operation: Option<String>,
    pub uncommitted: Vec<String>,
    pub lag_to_catch_up: Option<BranchLag>,
}

impl UnreadyBranch {
    pub(super) fn found_by(
        checked_branch: &CheckedBranch,
        branch_of_the_task: &str,
        purpose: ReadyBranchPurpose,
        accepted_branch: &AcceptedBranch,
        lag_to_catch_up: Option<BranchLag>,
    ) -> Option<Self> {
        let unready_branch = Self {
            branch_of_the_task: branch_of_the_task.to_owned(),
            purpose,
            misplaced_copy: accepted_branch.misplaced_copy_not_accepted_yet(
                MisplacedCopy::found_by(checked_branch, branch_of_the_task),
            ),
            unfinished_operation: accepted_branch
                .operation_not_accepted_yet(checked_branch.unfinished_operation.as_deref()),
            uncommitted: accepted_branch.files_not_accepted_yet(&checked_branch.uncommitted),
            lag_to_catch_up,
        };
        unready_branch.has_findings().then_some(unready_branch)
    }

    pub(super) fn left_with_files(
        uncommitted: &[String],
        branch_of_the_task: &str,
        accepted_branch: &AcceptedBranch,
    ) -> Option<Self> {
        let unready_branch = Self {
            branch_of_the_task: branch_of_the_task.to_owned(),
            purpose: ReadyBranchPurpose::EndOfTheTask,
            misplaced_copy: None,
            unfinished_operation: None,
            uncommitted: accepted_branch.files_not_accepted_yet(uncommitted),
            lag_to_catch_up: None,
        };
        unready_branch.has_findings().then_some(unready_branch)
    }

    fn has_findings(&self) -> bool {
        self.misplaced_copy.is_some()
            || self.unfinished_operation.is_some()
            || !self.uncommitted.is_empty()
    }
}
