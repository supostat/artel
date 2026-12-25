use artel_proto::CheckedBranch;

use super::{MisplacedCopy, UnreadyBranch};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct AcceptedBranch {
    uncommitted: Vec<String>,
    misplaced_copy: Option<MisplacedCopy>,
    unfinished_operation: Option<String>,
}

impl AcceptedBranch {
    pub(super) fn accept(&mut self, unready_branch: UnreadyBranch) {
        self.uncommitted.extend(unready_branch.uncommitted);
        if let Some(misplaced_copy) = unready_branch.misplaced_copy {
            self.misplaced_copy = Some(misplaced_copy);
        }
        if let Some(unfinished_operation) = unready_branch.unfinished_operation {
            self.unfinished_operation = Some(unfinished_operation);
        }
    }

    pub(super) fn files_not_accepted_yet(&self, uncommitted: &[String]) -> Vec<String> {
        uncommitted
            .iter()
            .filter(|file| !self.uncommitted.contains(file))
            .cloned()
            .collect()
    }

    pub(super) fn misplaced_copy_not_accepted_yet(
        &self,
        misplaced_copy: Option<MisplacedCopy>,
    ) -> Option<MisplacedCopy> {
        if misplaced_copy == self.misplaced_copy {
            None
        } else {
            misplaced_copy
        }
    }

    pub(super) fn operation_not_accepted_yet(
        &self,
        unfinished_operation: Option<&str>,
    ) -> Option<String> {
        if unfinished_operation == self.unfinished_operation.as_deref() {
            None
        } else {
            unfinished_operation.map(str::to_owned)
        }
    }

    pub(super) fn keeps_the_copy_from_a_sync(
        &self,
        checked_branch: &CheckedBranch,
        branch_of_the_task: &str,
    ) -> bool {
        let stays_off_its_branch = self.misplaced_copy.is_some()
            && self.misplaced_copy == MisplacedCopy::found_by(checked_branch, branch_of_the_task);
        let stays_in_an_operation = self.unfinished_operation.is_some()
            && self.unfinished_operation == checked_branch.unfinished_operation;
        stays_off_its_branch || stays_in_an_operation
    }
}
