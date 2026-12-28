use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

use super::ended_command::EndedCommand;
use super::git::Git;
use super::local_branch::LocalBranch;
use super::{
    BranchCommit, BranchLag, BranchState, Checkpoint, CopyError, CopyLock, ScriptOutcome,
    ScriptWatch, UnfinishedOperation,
};

const CHECKPOINT_AUTHOR_NAME: &str = "checkpoint";
const CHECKPOINT_AUTHOR_EMAIL: &str = "checkpoint@localhost";
const LENGTH_OF_THE_STATUS_BEFORE_A_FILE: usize = 3;
const MODE_OF_A_REPOSITORY_IN_A_TREE: &str = "160000";
const EMPTY_FILE: &str = "/dev/null";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskCopy {
    task: u64,
    directory: PathBuf,
    branch: Option<String>,
    lock: Option<CopyLock>,
}

impl TaskCopy {
    pub(crate) fn new(task: u64, directory: PathBuf, branch: Option<String>) -> Self {
        Self {
            task,
            directory,
            branch,
            lock: None,
        }
    }

    pub(crate) fn with_lock(self, lock: Option<CopyLock>) -> Self {
        Self { lock, ..self }
    }

    pub fn task(&self) -> u64 {
        self.task
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    pub fn branch(&self) -> Option<&str> {
        self.branch.as_deref()
    }

    pub fn refuse_a_lock(&self) -> Result<(), CopyError> {
        match &self.lock {
            Some(lock) => Err(CopyError::CopyIsLocked { lock: lock.clone() }),
            None => Ok(()),
        }
    }

    pub fn is_on_the_disk(&self) -> Result<bool, CopyError> {
        self.directory
            .try_exists()
            .map_err(CopyError::io(&self.directory))
    }

    pub fn has_uncommitted_changes(&self) -> Result<bool, CopyError> {
        Ok(self.is_on_the_disk()? && !self.uncommitted_files()?.is_empty())
    }

    pub fn uncommitted_files(&self) -> Result<Vec<String>, CopyError> {
        let scratch_directory = scratch_directory()?;
        let changes = self
            .git_on_a_copy_of_the_index_in(&scratch_directory)?
            .output_of(&[
                "status",
                "--porcelain",
                "-z",
                "--no-renames",
                "--untracked-files=normal",
            ])?;
        Ok(changes
            .split_terminator('\0')
            .filter_map(|change| change.get(LENGTH_OF_THE_STATUS_BEFORE_A_FILE..))
            .map(str::to_owned)
            .collect())
    }

    pub fn branch_state(
        &self,
        branch_of_the_task: &str,
        base: &str,
        start_of_the_task: &str,
    ) -> Result<BranchState, CopyError> {
        Ok(BranchState {
            current_branch: self.current_branch()?,
            unfinished_operation: UnfinishedOperation::found_in(&self.git())?,
            uncommitted_files: self.uncommitted_files()?,
            commits: self.commits_of_branch(branch_of_the_task, base, start_of_the_task)?,
        })
    }

    pub fn lag_behind(&self, main_branch: &str) -> Result<BranchLag, CopyError> {
        BranchLag::measured_in(&self.git(), main_branch)
    }

    pub fn run_script(
        &self,
        commands: &[String],
        environment: &BTreeMap<String, OsString>,
        watch: &impl ScriptWatch,
    ) -> Result<ScriptOutcome, CopyError> {
        let mut output = String::new();
        let mut start_of_the_last_command = 0;
        for command in commands {
            if watch.stop_is_requested() || watch.time_is_up() {
                return Ok(ScriptOutcome::of_a_stopped_script(
                    watch.time_is_up(),
                    output,
                    start_of_the_last_command,
                ));
            }
            start_of_the_last_command = output.len();
            output.push_str(&format!("$ {command}\n"));
            let mut shell = Command::new("sh");
            shell
                .arg("-c")
                .arg(command)
                .env_clear()
                .envs(environment)
                .current_dir(&self.directory);
            let EndedCommand {
                exit_code,
                output: command_output,
            } = EndedCommand::of(shell, watch).map_err(CopyError::io(&self.directory))?;
            output.push_str(&command_output);
            if !output.ends_with('\n') {
                output.push('\n');
            }
            if exit_code.is_none() {
                return Ok(ScriptOutcome::of_a_stopped_script(
                    watch.time_is_up(),
                    output,
                    start_of_the_last_command,
                ));
            }
            if exit_code != Some(0) {
                return Ok(ScriptOutcome::of_a_script_that_ended(
                    exit_code,
                    output,
                    start_of_the_last_command,
                ));
            }
        }
        Ok(ScriptOutcome::of_a_script_that_ended(
            Some(0),
            output,
            start_of_the_last_command,
        ))
    }

    pub fn head_commit(&self) -> Result<String, CopyError> {
        self.git().output_of(&["rev-parse", "HEAD"])
    }

    pub fn changes_since(&self, commit: &str) -> Result<String, CopyError> {
        let tree = self.tree_of_the_files_as_they_are()?;
        self.git()
            .output_of(&["diff", "--no-color", "--no-ext-diff", commit, &tree])
    }

    pub fn files_changed_between(
        &self,
        earlier_commit: &str,
        later_commit: &str,
        path_patterns: &[String],
    ) -> Result<Vec<String>, CopyError> {
        if path_patterns.is_empty() {
            return Ok(Vec::new());
        }
        let mut arguments = [
            "diff-tree",
            "-r",
            "-z",
            "--name-only",
            "--no-renames",
            "--ignore-submodules=none",
            earlier_commit,
            later_commit,
            "--",
        ]
        .map(str::to_owned)
        .to_vec();
        arguments.extend(
            path_patterns
                .iter()
                .map(|path_pattern| format!(":(glob){path_pattern}")),
        );
        let changed_files = self.git().output_of(&arguments)?;
        Ok(changed_files
            .split_terminator('\0')
            .map(str::to_owned)
            .collect())
    }

    pub fn save_checkpoint(&self, checkpoint: Checkpoint) -> Result<String, CopyError> {
        self.save_checkpoint_above(checkpoint, &["HEAD"])
    }

    pub(crate) fn save_checkpoint_once(&self, checkpoint: Checkpoint) -> Result<(), CopyError> {
        if !self.git().has_reference(&checkpoint.reference(self.task))? {
            self.save_checkpoint(checkpoint)?;
        }
        Ok(())
    }

    fn save_checkpoint_above(
        &self,
        checkpoint: Checkpoint,
        parents: &[&str],
    ) -> Result<String, CopyError> {
        let tree = self.tree_of_the_files_as_they_are()?;
        let message = checkpoint.commit_message();
        let mut arguments = vec!["commit-tree", &tree, "-m", &message];
        for parent in parents {
            arguments.extend(["-p", parent]);
        }
        let commit = self.git_of_the_checkpoint_author().output_of(&arguments)?;
        self.git()
            .output_of(&["update-ref", &checkpoint.reference(self.task), &commit])?;
        Ok(commit)
    }

    pub fn restore(
        &self,
        checkpoint: Checkpoint,
        restoring_event: u64,
        branch_of_the_task: &str,
    ) -> Result<String, CopyError> {
        self.refuse_a_restore(checkpoint, branch_of_the_task)?;
        let commit_before_the_restore =
            self.save_checkpoint_before_restore(restoring_event, branch_of_the_task)?;
        self.return_files_to(checkpoint, branch_of_the_task)?;
        Ok(commit_before_the_restore)
    }

    pub fn refuse_a_restore(
        &self,
        checkpoint: Checkpoint,
        branch_of_the_task: &str,
    ) -> Result<(), CopyError> {
        let reference = checkpoint.reference(self.task);
        if !self.git().has_reference(&reference)? {
            return Err(CopyError::CheckpointNotFound { reference });
        }
        self.refuse_a_branch_open_elsewhere(branch_of_the_task)
    }

    pub fn save_checkpoint_before_restore_once(
        &self,
        restoring_event: u64,
        branch_of_the_task: &str,
    ) -> Result<String, CopyError> {
        let reference = Checkpoint::BeforeRestore {
            event: restoring_event,
        }
        .reference(self.task);
        if self.git().has_reference(&reference)? {
            return self.git().output_of(&["rev-parse", &reference]);
        }
        self.save_checkpoint_before_restore(restoring_event, branch_of_the_task)
    }

    pub fn return_files_to(
        &self,
        checkpoint: Checkpoint,
        branch_of_the_task: &str,
    ) -> Result<(), CopyError> {
        let reference = checkpoint.reference(self.task);
        let branch_reference = LocalBranch::named(branch_of_the_task).reference();
        if let Some(unfinished_operation) = UnfinishedOperation::found_in(&self.git())? {
            unfinished_operation.forget_in(&self.git_of_the_checkpoint_author())?;
        }
        self.git()
            .output_of(&["read-tree", "--reset", "-u", &reference])?;
        self.git()
            .output_of(&["clean", "--force", "-d", "--quiet"])?;
        self.git()
            .output_of(&["symbolic-ref", "HEAD", &branch_reference])?;
        let commit_under_the_checkpoint = format!("{reference}^");
        self.git()
            .output_of(&["reset", "--quiet", "--mixed", &commit_under_the_checkpoint])?;
        Ok(())
    }

    pub fn refuse_files_that_cannot_be_carried_over(&self, branch: &str) -> Result<(), CopyError> {
        if let Some(unfinished_operation) = UnfinishedOperation::found_in(&self.git())? {
            return Err(CopyError::OperationNotFinished {
                operation: unfinished_operation.git_command(),
            });
        }
        match self.current_branch()? {
            None => {
                return Err(CopyError::CopyOnNoBranch {
                    branch: branch.to_owned(),
                });
            }
            Some(current_branch) if current_branch != branch => {
                return Err(CopyError::CopyOnAnotherBranch {
                    current_branch,
                    branch: branch.to_owned(),
                });
            }
            Some(_) => {}
        }
        match self
            .repositories_a_checkpoint_does_not_keep()?
            .into_iter()
            .next()
        {
            Some(path) => Err(CopyError::RepositoryInsideCopy { path }),
            None => Ok(()),
        }
    }

    pub fn lay_out_the_files_of(&self, reference: &str) -> Result<(), CopyError> {
        if self.head_commit()? != self.git().commit_under(reference)? {
            return Err(CopyError::BranchMovedSinceTheCheckpoint {
                reference: reference.to_owned(),
            });
        }
        self.lay_out_the_files_over_any_commit(reference)
    }

    pub fn lay_out_the_files_over_any_commit(&self, reference: &str) -> Result<(), CopyError> {
        self.git()
            .output_of(&["read-tree", "--reset", "-u", reference])?;
        self.git()
            .output_of(&["reset", "--quiet", "--mixed", "HEAD"])?;
        Ok(())
    }

    pub(crate) fn is_the_same_as_in(&self, reference: &str) -> Result<bool, CopyError> {
        Ok(self.head_commit()? == self.git().commit_under(reference)?
            && self.tree_of_the_files_as_they_are()? == self.git().tree_of(reference)?)
    }

    pub(crate) fn current_branch(&self) -> Result<Option<String>, CopyError> {
        let current_branch = self.git().output_of(&["branch", "--show-current"])?;
        Ok(Some(current_branch).filter(|branch| !branch.is_empty()))
    }

    pub(crate) fn git(&self) -> Git<'_> {
        Git::only_in_directory(&self.directory)
    }

    fn git_of_the_checkpoint_author(&self) -> Git<'_> {
        self.git()
            .with_variable("GIT_AUTHOR_NAME", CHECKPOINT_AUTHOR_NAME)
            .with_variable("GIT_AUTHOR_EMAIL", CHECKPOINT_AUTHOR_EMAIL)
            .with_variable("GIT_COMMITTER_NAME", CHECKPOINT_AUTHOR_NAME)
            .with_variable("GIT_COMMITTER_EMAIL", CHECKPOINT_AUTHOR_EMAIL)
    }

    fn repositories_a_checkpoint_does_not_keep(&self) -> Result<Vec<String>, CopyError> {
        let repositories_in_the_last_commit = self.repositories_named_in("HEAD")?;
        let uncommitted_files = self.uncommitted_files()?;
        let mut repositories =
            self.repositories_named_in(&self.tree_of_the_files_as_they_are()?)?;
        repositories.retain(|path| {
            let own_git_directory = self.directory.join(path).join(".git");
            let is_a_clean_submodule = own_git_directory.is_file()
                && repositories_in_the_last_commit.contains(path)
                && !uncommitted_files.contains(path);
            own_git_directory.exists() && !is_a_clean_submodule
        });
        Ok(repositories)
    }

    fn repositories_named_in(&self, tree: &str) -> Result<Vec<String>, CopyError> {
        let entries = self.git().output_of(&["ls-tree", "-r", "-z", tree])?;
        Ok(entries
            .split_terminator('\0')
            .filter(|entry| entry.starts_with(MODE_OF_A_REPOSITORY_IN_A_TREE))
            .filter_map(|entry| entry.split_once('\t'))
            .map(|(_, path)| path.to_owned())
            .collect())
    }

    fn save_checkpoint_before_restore(
        &self,
        restoring_event: u64,
        branch_of_the_task: &str,
    ) -> Result<String, CopyError> {
        let branch_reference = LocalBranch::named(branch_of_the_task).reference();
        let checkpoint = Checkpoint::BeforeRestore {
            event: restoring_event,
        };
        if !self.git().has_reference(&branch_reference)? {
            return self.save_checkpoint(checkpoint);
        }
        let last_commit_of_the_branch = self.git().output_of(&["rev-parse", &branch_reference])?;
        if last_commit_of_the_branch == self.head_commit()? {
            return self.save_checkpoint(checkpoint);
        }
        self.save_checkpoint_above(checkpoint, &["HEAD", &last_commit_of_the_branch])
    }

    fn refuse_a_branch_open_elsewhere(&self, branch: &str) -> Result<(), CopyError> {
        match LocalBranch::named(branch).directory_it_is_open_in(&self.git())? {
            Some(directory) if directory != self.directory => Err(CopyError::BranchOpenElsewhere {
                branch: branch.to_owned(),
                directory,
            }),
            _ => Ok(()),
        }
    }

    fn commits_of_branch(
        &self,
        branch: &str,
        base: &str,
        start_of_the_task: &str,
    ) -> Result<Vec<BranchCommit>, CopyError> {
        let local_branch = LocalBranch::named(branch);
        if !local_branch.exists_in(&self.git())? {
            return Ok(Vec::new());
        }
        let branch_reference = local_branch.reference();
        let commits = self.git().output_of(&[
            "log",
            "--no-show-signature",
            "--reverse",
            BranchCommit::LOG_FORMAT,
            &format!("{base}..{branch_reference}"),
            "--",
        ])?;
        let made_by_the_task =
            self.commits_made_by_the_task(&branch_reference, base, start_of_the_task)?;
        Ok(commits
            .lines()
            .filter_map(|line| BranchCommit::from_log_line(line, &made_by_the_task))
            .collect())
    }

    fn commits_made_by_the_task(
        &self,
        branch_reference: &str,
        base: &str,
        start_of_the_task: &str,
    ) -> Result<HashSet<String>, CopyError> {
        let commits = self.git().output_of(&[
            "rev-list",
            "--cherry-pick",
            "--right-only",
            &format!("{start_of_the_task}...{branch_reference}"),
            &format!("^{base}"),
            "--",
        ])?;
        Ok(commits.lines().map(str::to_owned).collect())
    }

    fn tree_of_the_files_as_they_are(&self) -> Result<String, CopyError> {
        let scratch_directory = scratch_directory()?;
        let git_on_scratch_index = self.git_on_a_copy_of_the_index_in(&scratch_directory)?;
        self.link_repositories_without_commits(&git_on_scratch_index)?;
        git_on_scratch_index.output_of(&["add", "--all"])?;
        git_on_scratch_index.output_of(&["write-tree"])
    }

    fn link_repositories_without_commits(
        &self,
        git_on_scratch_index: &Git<'_>,
    ) -> Result<(), CopyError> {
        let untracked_paths = git_on_scratch_index.output_of(&[
            "ls-files",
            "--others",
            "--killed",
            "--exclude-standard",
            "-z",
        ])?;
        let untracked_repositories = untracked_paths
            .split_terminator('\0')
            .filter_map(|path| path.strip_suffix('/'));
        for repository in untracked_repositories {
            let has_a_commit = Git::only_in_directory(&self.directory.join(repository))
                .answers_yes(&["rev-parse", "--verify", "--quiet", "HEAD"])?;
            if has_a_commit {
                continue;
            }
            let empty_tree = self
                .git()
                .output_of(&["hash-object", "-t", "tree", EMPTY_FILE])?;
            git_on_scratch_index.output_of(&[
                "update-index",
                "--add",
                "--replace",
                "--cacheinfo",
                &format!("{MODE_OF_A_REPOSITORY_IN_A_TREE},{empty_tree},{repository}"),
            ])?;
        }
        Ok(())
    }

    fn git_on_a_copy_of_the_index_in(
        &self,
        scratch_directory: &TempDir,
    ) -> Result<Git<'_>, CopyError> {
        let scratch_index = scratch_directory.path().join("index");
        let index_of_the_copy = PathBuf::from(self.git().output_of(&[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "index",
        ])?);
        copy_with_its_modification_time(&index_of_the_copy, &scratch_index)
            .map_err(CopyError::io(&index_of_the_copy))?;
        let git_on_scratch_index = self.git().with_variable("GIT_INDEX_FILE", &scratch_index);
        self.reveal_files_hidden_from_git(&git_on_scratch_index)?;
        Ok(git_on_scratch_index)
    }

    fn reveal_files_hidden_from_git(
        &self,
        git_on_scratch_index: &Git<'_>,
    ) -> Result<(), CopyError> {
        let marked_files = git_on_scratch_index.output_of(&["ls-files", "-v", "-z"])?;
        let mut assumed_unchanged = Vec::new();
        let mut skipped_though_present = Vec::new();
        for marked_file in marked_files.split_terminator('\0') {
            let Some((mark, file)) = marked_file.split_once(' ') else {
                continue;
            };
            if mark.chars().all(char::is_lowercase) {
                assumed_unchanged.push(file);
            }
            if mark.eq_ignore_ascii_case("s")
                && self.directory.join(file).symlink_metadata().is_ok()
            {
                skipped_though_present.push(file);
            }
        }
        for (option, files) in [
            ("--no-assume-unchanged", assumed_unchanged),
            ("--no-skip-worktree", skipped_though_present),
        ] {
            if !files.is_empty() {
                let arguments = [&["update-index", option, "--"], files.as_slice()].concat();
                git_on_scratch_index.output_of(&arguments)?;
            }
        }
        Ok(())
    }
}

fn scratch_directory() -> Result<TempDir, CopyError> {
    tempfile::tempdir().map_err(CopyError::io(&std::env::temp_dir()))
}

fn copy_with_its_modification_time(source: &Path, destination: &Path) -> io::Result<()> {
    fs::copy(source, destination)?;
    File::options()
        .write(true)
        .open(destination)?
        .set_modified(fs::metadata(source)?.modified()?)
}
