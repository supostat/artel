use artel_proto::ShownCopy;
use artel_worktree::{BranchLag, CopyError, TaskCopy};

pub struct BranchPoint {
    pub base: String,
    pub lag: Option<BranchLag>,
}

impl BranchPoint {
    pub fn of(copy: &TaskCopy, copy_in_the_journal: &ShownCopy) -> Result<Self, CopyError> {
        let lag = copy_in_the_journal
            .base_branch
            .as_deref()
            .map(|main_branch| copy.lag_behind(main_branch))
            .transpose()?;
        let common_ancestor = lag.as_ref().and_then(|lag| lag.common_ancestor.clone());
        Ok(Self {
            base: common_ancestor.unwrap_or_else(|| copy_in_the_journal.base.clone()),
            lag,
        })
    }
}
