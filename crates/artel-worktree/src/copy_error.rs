use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

use super::CopyLock;

#[derive(Debug, Error)]
pub enum CopyError {
    #[error("working copy path {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("git could not be started: {source}")]
    GitNotStarted {
        #[source]
        source: io::Error,
    },
    #[error("git {arguments} failed in {directory}: {output}")]
    GitFailed {
        arguments: String,
        directory: PathBuf,
        output: String,
    },
    #[error("directory of working copies {root} lies inside the repository {repository}")]
    CopiesInsideRepository { root: PathBuf, repository: PathBuf },
    #[error("`{path}` of `worktree.{key}` is missing in the repository {repository}")]
    SourceMissing {
        key: &'static str,
        path: String,
        repository: PathBuf,
    },
    #[error("`{path}` of `worktree.{key}` is tracked by the repository")]
    PathTrackedByRepository { key: &'static str, path: String },
    #[error(
        "{directory} is a working copy on a branch, the readiness check makes its own copies \
         without one: move that copy to another place or remove it"
    )]
    PlaceOfTheCheckTaken { directory: PathBuf },
    #[error("task {task} has no working copy")]
    NoCopyOfTask { task: u64 },
    #[error("working copy of task {task} has uncommitted changes")]
    UncommittedChanges { task: u64 },
    #[error("checkpoint {reference} does not exist")]
    CheckpointNotFound { reference: String },
    #[error(
        "branch {branch} is open in {directory}: switch that directory to another branch first"
    )]
    BranchOpenElsewhere { branch: String, directory: PathBuf },
    #[error("there is no local branch {branch} in the repository")]
    NoSuchLocalBranch { branch: String },
    #[error(
        "branch {branch} is the main branch of the project, a task does not work on it: \
         the main branch is `worktree.base` or, without it, the branch the repository stands on"
    )]
    MainBranchNotForTasks { branch: String },
    #[error("main branch {reference} does not exist")]
    MainBranchNotFound { reference: String },
    #[error("the working copy does not stand on branch {branch} of the task")]
    NotOnBranchOfTask { branch: String },
    #[error("the working copy stands on branch {current_branch} and not on its own, {branch}")]
    CopyOnAnotherBranch {
        current_branch: String,
        branch: String,
    },
    #[error("the working copy stands on no branch, its own is {branch}")]
    CopyOnNoBranch { branch: String },
    #[error("the working copy is in the middle of `git {operation}`")]
    OperationNotFinished { operation: &'static str },
    #[error(
        "{path} in the working copy is a git repository of its own, \
         its files are not saved together with the copy"
    )]
    RepositoryInsideCopy { path: String },
    #[error("the working copy of task {task} has changed since it was saved in {reference}")]
    CopyChangedSinceTheCheckpoint { task: u64, reference: String },
    #[error("the working copy is {lock}")]
    CopyIsLocked { lock: CopyLock },
    #[error(
        "{directory} is no longer counted among the working copies of the project, \
         but it is still on the disk: remove it by hand"
    )]
    DirectoryLeftOnTheDisk { directory: PathBuf },
    #[error(
        "the branch no longer ends with the commit under {reference}: \
         the files saved there would undo what the branch got since"
    )]
    BranchMovedSinceTheCheckpoint { reference: String },
}

impl CopyError {
    pub(crate) fn io(path: &Path) -> impl FnOnce(io::Error) -> Self {
        move |source| Self::Io {
            path: path.to_owned(),
            source,
        }
    }
}
