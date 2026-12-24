use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::CopyError;
use super::git::Git;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnfinishedOperation {
    Rebase,
    PatchSeries,
    Merge,
    CherryPick,
    Revert,
    Bisect,
}

impl UnfinishedOperation {
    pub fn git_command(self) -> &'static str {
        match self {
            Self::Rebase => "rebase",
            Self::PatchSeries => "am",
            Self::Merge => "merge",
            Self::CherryPick => "cherry-pick",
            Self::Revert => "revert",
            Self::Bisect => "bisect",
        }
    }

    pub(crate) fn forget_in(self, git: &Git<'_>) -> Result<(), CopyError> {
        match self {
            Self::Bisect => git.output_of(&["bisect", "reset", "HEAD"])?,
            Self::Rebase | Self::PatchSeries | Self::Merge | Self::CherryPick | Self::Revert => {
                git.output_of(&[self.git_command(), "--quit"])?
            }
        };
        Ok(())
    }

    pub(crate) fn found_in(git: &Git<'_>) -> Result<Option<Self>, CopyError> {
        let git_directory = PathBuf::from(git.output_of(&["rev-parse", "--absolute-git-dir"])?);
        if exists(&git_directory.join("rebase-apply/applying"))? {
            return Ok(Some(Self::PatchSeries));
        }
        if exists(&git_directory.join("rebase-merge"))?
            || exists(&git_directory.join("rebase-apply"))?
        {
            return Ok(Some(Self::Rebase));
        }
        for (head_of_the_operation, operation) in [
            ("MERGE_HEAD", Self::Merge),
            ("CHERRY_PICK_HEAD", Self::CherryPick),
            ("REVERT_HEAD", Self::Revert),
        ] {
            if git.answers_yes(&["rev-parse", "--verify", "--quiet", head_of_the_operation])? {
                return Ok(Some(operation));
            }
        }
        if let Some(operation) = operation_with_commits_still_to_take(&git_directory)? {
            return Ok(Some(operation));
        }
        Ok(exists(&git_directory.join("BISECT_LOG"))?.then_some(Self::Bisect))
    }
}

fn exists(path: &Path) -> Result<bool, CopyError> {
    path.try_exists().map_err(CopyError::io(path))
}

fn operation_with_commits_still_to_take(
    git_directory: &Path,
) -> Result<Option<UnfinishedOperation>, CopyError> {
    let list_of_commits = git_directory.join("sequencer/todo");
    let commits_to_take = match fs::read_to_string(&list_of_commits) {
        Ok(commits_to_take) => commits_to_take,
        Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(CopyError::io(&list_of_commits)(source)),
    };
    Ok(match commits_to_take.split_whitespace().next() {
        Some("pick") => Some(UnfinishedOperation::CherryPick),
        Some("revert") => Some(UnfinishedOperation::Revert),
        _ => None,
    })
}
