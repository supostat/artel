use std::fmt;

const MARK_OF_A_LOCK: &str = "locked";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyLock {
    reason: Option<String>,
}

impl CopyLock {
    pub(crate) fn found_in(description_of_the_worktree: &str) -> Option<Self> {
        description_of_the_worktree
            .lines()
            .find_map(|line| match line.split_once(' ') {
                None if line == MARK_OF_A_LOCK => Some(Self { reason: None }),
                Some((MARK_OF_A_LOCK, reason)) => Some(Self {
                    reason: Some(reason.to_owned()),
                }),
                _ => None,
            })
    }
}

impl fmt::Display for CopyLock {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("locked with `git worktree lock`")?;
        match &self.reason {
            Some(reason) => write!(formatter, ": {reason}"),
            None => Ok(()),
        }
    }
}
