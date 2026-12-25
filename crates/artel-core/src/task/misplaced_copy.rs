use artel_proto::CheckedBranch;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MisplacedCopy {
    OnAnotherBranch(String),
    OnNoBranch,
}

impl MisplacedCopy {
    pub(super) fn found_by(
        checked_branch: &CheckedBranch,
        branch_of_the_task: &str,
    ) -> Option<Self> {
        match &checked_branch.current_branch {
            Some(current_branch) if current_branch == branch_of_the_task => None,
            Some(current_branch) => Some(Self::OnAnotherBranch(current_branch.clone())),
            None if checked_branch.unfinished_operation.is_some() => None,
            None => Some(Self::OnNoBranch),
        }
    }
}
