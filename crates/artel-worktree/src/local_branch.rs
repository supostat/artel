use std::path::PathBuf;

use super::CopyError;
use super::git::Git;

pub(crate) struct LocalBranch<'name> {
    name: &'name str,
}

impl<'name> LocalBranch<'name> {
    pub(crate) fn named(name: &'name str) -> Self {
        Self { name }
    }

    pub(crate) fn reference(&self) -> String {
        format!("refs/heads/{}", self.name)
    }

    pub(crate) fn exists_in(&self, git: &Git<'_>) -> Result<bool, CopyError> {
        git.has_reference(&self.reference())
    }

    pub(crate) fn last_commit_in(&self, git: &Git<'_>) -> Result<String, CopyError> {
        git.output_of(&["rev-parse", "--verify", &self.reference()])
    }

    pub(crate) fn directory_it_is_open_in(
        &self,
        git: &Git<'_>,
    ) -> Result<Option<PathBuf>, CopyError> {
        let directory = git.output_of(&[
            "for-each-ref",
            "--format=%(worktreepath)",
            &self.reference(),
        ])?;
        Ok(Some(directory)
            .filter(|directory| !directory.is_empty())
            .map(PathBuf::from))
    }
}
