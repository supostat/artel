use artel_proto::CheckedBranch;

use super::{MisplacedCopy, ReadyBranchPurpose};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadyBranch {
    pub branch_of_the_task: String,
    pub purpose: ReadyBranchPurpose,
    pub misplaced_copy: Option<MisplacedCopy>,
    pub unfinished_operation: Option<String>,
    pub uncommitted: Vec<String>,
}

impl UnreadyBranch {
    pub(super) fn found_by(
        checked_branch: &CheckedBranch,
        branch_of_the_task: &str,
        purpose: ReadyBranchPurpose,
        accepted_files: &[String],
    ) -> Option<Self> {
        let misplaced_copy = match &checked_branch.current_branch {
            Some(current_branch) if current_branch == branch_of_the_task => None,
            Some(current_branch) => Some(MisplacedCopy::OnAnotherBranch(current_branch.clone())),
            None if checked_branch.unfinished_operation.is_some() => None,
            None => Some(MisplacedCopy::OnNoBranch),
        };
        let unready_branch = Self {
            branch_of_the_task: branch_of_the_task.to_owned(),
            purpose,
            misplaced_copy,
            unfinished_operation: checked_branch.unfinished_operation.clone(),
            uncommitted: files_not_accepted_yet(&checked_branch.uncommitted, accepted_files),
        };
        unready_branch.has_findings().then_some(unready_branch)
    }

    pub(super) fn left_with_files(
        uncommitted: &[String],
        branch_of_the_task: &str,
        accepted_files: &[String],
    ) -> Option<Self> {
        let unready_branch = Self {
            branch_of_the_task: branch_of_the_task.to_owned(),
            purpose: ReadyBranchPurpose::EndOfTheTask,
            misplaced_copy: None,
            unfinished_operation: None,
            uncommitted: files_not_accepted_yet(uncommitted, accepted_files),
        };
        unready_branch.has_findings().then_some(unready_branch)
    }

    fn has_findings(&self) -> bool {
        self.misplaced_copy.is_some()
            || self.unfinished_operation.is_some()
            || !self.uncommitted.is_empty()
    }
}

fn files_not_accepted_yet(uncommitted: &[String], accepted_files: &[String]) -> Vec<String> {
    uncommitted
        .iter()
        .filter(|file| !accepted_files.contains(file))
        .cloned()
        .collect()
}
