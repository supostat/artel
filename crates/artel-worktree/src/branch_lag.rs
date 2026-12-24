use super::CopyError;
use super::git::Git;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchLag {
    pub main_commit: String,
    pub commits_behind: usize,
    pub common_ancestor: Option<String>,
}

impl BranchLag {
    pub(crate) fn measured_in(git: &Git<'_>, main_branch: &str) -> Result<Self, CopyError> {
        let main_commit = git
            .output_when_found(&["rev-parse", "--verify", "--quiet", main_branch])?
            .ok_or_else(|| CopyError::MainBranchNotFound {
                reference: main_branch.to_owned(),
            })?;
        let missing_commits = git.output_of(&["rev-list", &format!("HEAD..{main_commit}")])?;
        let common_ancestor = git.output_when_found(&["merge-base", "HEAD", &main_commit])?;
        Ok(Self {
            commits_behind: missing_commits.lines().count(),
            common_ancestor,
            main_commit,
        })
    }
}
