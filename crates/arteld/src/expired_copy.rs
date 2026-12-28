use std::path::PathBuf;

use artel_worktree::{CopyError, ProjectCopies};

use crate::copy_removal::CopyRemoval;

pub struct ExpiredCopy {
    pub copies: ProjectCopies,
    pub task: u64,
    pub directory: PathBuf,
    pub branch: String,
    pub teardown_problem: Option<String>,
}

impl ExpiredCopy {
    pub fn is_gone_after_its_checkpoint(&self) -> Result<bool, CopyError> {
        self.copies
            .is_gone_after_its_checkpoint(self.task, &self.directory)
    }

    pub fn teardown_problem_of_a_copy_on_the_disk(&self) -> Option<&String> {
        self.teardown_problem
            .as_ref()
            .filter(|_| self.directory.exists())
    }

    pub fn remove(&self) -> CopyRemoval {
        if let Some(problem) = self.teardown_problem_of_a_copy_on_the_disk() {
            return CopyRemoval::Kept {
                reason: problem.clone(),
            };
        }
        match self.checkpoint_after_the_removal() {
            Ok(checkpoint) => CopyRemoval::Removed { checkpoint },
            Err(obstacle) => CopyRemoval::Kept {
                reason: obstacle.to_string(),
            },
        }
    }

    fn checkpoint_after_the_removal(&self) -> Result<Option<String>, CopyError> {
        self.copies
            .remove_with_a_checkpoint(self.task, &self.directory, &self.branch)?;
        self.copies
            .uncommitted_work_saved_before_the_removal(self.task)
    }
}
