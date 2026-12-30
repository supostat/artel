use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use super::git::Git;
use super::local_branch::LocalBranch;
use super::{
    CheckedCommit, Checkpoint, CopyError, CopyLock, CopySettings, TaskCopy, UncommittedChanges,
};

const BRANCH_OF_THE_MAIN_COPY: &str = "HEAD";
const PLACE_OF_LOCAL_BRANCHES: &str = "refs/heads/";
const PLACE_OF_REMOTE_BRANCHES: &str = "refs/remotes/";
const LOCKS_GIT_CAN_DO_WITHOUT: &str = "GIT_OPTIONAL_LOCKS";
const DETACHED_WORKTREE: &str = "detached";
const LETTERS_OF_ANY_LANGUAGE_AS_THEY_ARE: &str = "core.quotePath=false";

#[derive(Debug, Clone)]
pub struct ProjectCopies {
    project: String,
    repository: PathBuf,
    root: PathBuf,
    settings: CopySettings,
}

impl ProjectCopies {
    pub fn new(
        project: &str,
        repository: impl Into<PathBuf>,
        default_root: impl Into<PathBuf>,
        settings: CopySettings,
    ) -> Self {
        let root = match settings.root() {
            Some(root) => root.to_owned(),
            None => default_root.into(),
        };
        Self {
            project: project.to_owned(),
            repository: repository.into(),
            root,
            settings,
        }
    }

    pub fn with_files_to_copy(self, files: Vec<String>) -> Self {
        Self {
            settings: self.settings.with_copy(files),
            ..self
        }
    }

    pub fn directory_of_the_check(&self, name_of_the_copy: &str) -> Result<PathBuf, CopyError> {
        Ok(resolved(&self.root)?.join(format!("{}-check-{name_of_the_copy}", self.project)))
    }

    pub fn create_for_the_check(&self, directory: &Path, commit: &str) -> Result<(), CopyError> {
        self.prepared_root(commit)?;
        if self.holds_a_copy_of_the_check(directory)? {
            self.remove_after_the_check(directory)?;
        }
        self.git().output_of(&[
            OsStr::new("worktree"),
            OsStr::new("add"),
            OsStr::new("--quiet"),
            OsStr::new("--detach"),
            OsStr::new("--"),
            directory.as_os_str(),
            OsStr::new(commit),
        ])?;
        self.bring_paths_outside_git(directory)
    }

    pub fn holds_a_copy_of_the_check(&self, directory: &Path) -> Result<bool, CopyError> {
        match self.worktree_at(directory)? {
            None => Ok(false),
            Some(worktree) if worktree.lines().any(|line| line == DETACHED_WORKTREE) => Ok(true),
            Some(_) => Err(CopyError::PlaceOfTheCheckTaken {
                directory: directory.to_owned(),
            }),
        }
    }

    pub fn remove_after_the_check(&self, directory: &Path) -> Result<(), CopyError> {
        if self.worktree_at(directory)?.is_none() {
            return Ok(());
        }
        let removal_even_of_a_locked_copy = [
            OsStr::new("worktree"),
            OsStr::new("remove"),
            OsStr::new("--force"),
            OsStr::new("--force"),
            OsStr::new("--"),
            directory.as_os_str(),
        ];
        let removed_by_git = self.git().output_of(&removal_even_of_a_locked_copy);
        let is_still_on_the_disk = directory.try_exists().map_err(CopyError::io(directory))?;
        if removed_by_git.is_err() && is_still_on_the_disk {
            fs::remove_dir_all(directory).map_err(CopyError::io(directory))?;
            self.git().output_of(&removal_even_of_a_locked_copy)?;
            return Ok(());
        }
        removed_by_git.map(|_| ())
    }

    pub fn create(&self, task: u64, title: &str) -> Result<TaskCopy, CopyError> {
        let branch = self.settings.branch().branch_of(task, title);
        let start_point = self.start_point();
        let directory = self.directory_for_a_copy(task, start_point)?;
        self.git().output_of(&[
            OsStr::new("worktree"),
            OsStr::new("add"),
            OsStr::new("--quiet"),
            OsStr::new("--no-track"),
            OsStr::new("-b"),
            OsStr::new(&branch),
            OsStr::new("--"),
            directory.as_os_str(),
            OsStr::new(start_point),
        ])?;
        self.with_paths_outside_git(TaskCopy::new(task, directory, Some(branch)))
    }

    pub fn create_on_existing_branch(
        &self,
        task: u64,
        branch: &str,
    ) -> Result<TaskCopy, CopyError> {
        self.refuse_a_branch_unfit_for_a_copy(branch, None)?;
        let directory = self.directory_for_a_copy(task, &LocalBranch::named(branch).reference())?;
        self.git().output_of(&[
            OsStr::new("worktree"),
            OsStr::new("add"),
            OsStr::new("--quiet"),
            OsStr::new("--"),
            directory.as_os_str(),
            OsStr::new(branch),
        ])?;
        self.with_paths_outside_git(TaskCopy::new(task, directory, Some(branch.to_owned())))
    }

    pub fn refuse_a_branch_unfit_for_a_copy(
        &self,
        branch: &str,
        copy_to_be_replaced: Option<&TaskCopy>,
    ) -> Result<(), CopyError> {
        let local_branch = LocalBranch::named(branch);
        if !local_branch.exists_in(&self.git())? {
            return Err(CopyError::NoSuchLocalBranch {
                branch: branch.to_owned(),
            });
        }
        if self.is_the_main_branch(branch)? {
            return Err(CopyError::MainBranchNotForTasks {
                branch: branch.to_owned(),
            });
        }
        match local_branch.directory_it_is_open_in(&self.git())? {
            Some(directory)
                if copy_to_be_replaced.is_none_or(|copy| copy.directory() != directory) =>
            {
                Err(CopyError::BranchOpenElsewhere {
                    branch: branch.to_owned(),
                    directory,
                })
            }
            _ => Ok(()),
        }
    }

    pub fn main_branch(&self) -> Result<Option<String>, CopyError> {
        let reference = self.git().output_of(&[
            "rev-parse",
            "--verify",
            "--symbolic-full-name",
            self.start_point(),
        ])?;
        let is_a_branch = [PLACE_OF_LOCAL_BRANCHES, PLACE_OF_REMOTE_BRANCHES]
            .iter()
            .any(|place| reference.starts_with(place));
        Ok(is_a_branch.then_some(reference))
    }

    pub fn checked_commit(&self) -> Result<CheckedCommit, CopyError> {
        CheckedCommit::at(&self.repository, self.start_point())
    }

    pub fn count_uncommitted_files_of_the_repository(&self) -> Result<usize, CopyError> {
        let changes = self
            .git()
            .with_variable(LOCKS_GIT_CAN_DO_WITHOUT, "0")
            .output_of(&[
                "status",
                "--porcelain",
                "-z",
                "--no-renames",
                "--untracked-files=all",
            ])?;
        Ok(changes.split_terminator('\0').count())
    }

    pub fn bring_into_a_copy(&self, path: &str) -> bool {
        self.settings
            .share()
            .iter()
            .chain(self.settings.copy())
            .any(|brought| Path::new(path).starts_with(brought))
    }

    pub fn setup(&self) -> &[String] {
        self.settings.setup()
    }

    pub fn teardown(&self) -> &[String] {
        self.settings.teardown()
    }

    pub fn share_targets(&self) -> Vec<PathBuf> {
        self.settings
            .share()
            .iter()
            .map(|path| self.repository.join(path))
            .collect()
    }

    pub fn list(&self) -> Result<Vec<TaskCopy>, CopyError> {
        let root = resolved(&self.root)?;
        let mut copies: Vec<TaskCopy> = self
            .worktrees()?
            .split("\n\n")
            .filter_map(|worktree| self.copy_described_by(worktree, &root))
            .collect();
        copies.sort_by_key(TaskCopy::task);
        Ok(copies)
    }

    pub fn of_task(&self, task: u64) -> Result<Option<TaskCopy>, CopyError> {
        Ok(self.list()?.into_iter().find(|copy| copy.task() == task))
    }

    pub fn remove(
        &self,
        task: u64,
        uncommitted_changes: UncommittedChanges,
    ) -> Result<(), CopyError> {
        let copy = self
            .of_task(task)?
            .ok_or(CopyError::NoCopyOfTask { task })?;
        let directory = copy.directory().as_os_str();
        match uncommitted_changes {
            UncommittedChanges::Keep if copy.has_uncommitted_changes()? => {
                return Err(CopyError::UncommittedChanges { task });
            }
            UncommittedChanges::Keep => self.git().output_of(&[
                OsStr::new("worktree"),
                OsStr::new("remove"),
                OsStr::new("--"),
                directory,
            ])?,
            UncommittedChanges::Discard => self.git().output_of(&[
                OsStr::new("worktree"),
                OsStr::new("remove"),
                OsStr::new("--force"),
                OsStr::new("--"),
                directory,
            ])?,
        };
        Ok(())
    }

    pub fn remove_if_present(
        &self,
        task: u64,
        uncommitted_changes: UncommittedChanges,
    ) -> Result<(), CopyError> {
        match self.of_task(task)? {
            Some(_) => self.remove(task, uncommitted_changes),
            None => Ok(()),
        }
    }

    pub fn remove_if_saved_in(&self, reference: &str, task: u64) -> Result<(), CopyError> {
        let Some(copy) = self.of_task(task)? else {
            return Ok(());
        };
        if copy.is_on_the_disk()? && !copy.is_the_same_as_in(reference)? {
            return Err(CopyError::CopyChangedSinceTheCheckpoint {
                task,
                reference: reference.to_owned(),
            });
        }
        self.remove(task, UncommittedChanges::Discard)
    }

    pub fn remove_with_a_checkpoint(
        &self,
        task: u64,
        directory: &Path,
        branch: &str,
    ) -> Result<(), CopyError> {
        let Some(copy) = self.of_task(task)? else {
            return refuse_a_directory_left_on_the_disk(directory);
        };
        copy.refuse_a_lock()?;
        if copy.is_on_the_disk()? {
            copy.refuse_files_that_cannot_be_carried_over(branch)?;
            copy.save_checkpoint_once(Checkpoint::BeforeRemoval)?;
        }
        self.remove_if_saved_in(&Checkpoint::BeforeRemoval.reference(task), task)
    }

    pub fn is_gone_after_its_checkpoint(
        &self,
        task: u64,
        directory: &Path,
    ) -> Result<bool, CopyError> {
        let is_on_the_disk = directory.try_exists().map_err(CopyError::io(directory))?
            || self
                .of_task(task)?
                .map_or(Ok(false), |copy| copy.is_on_the_disk())?;
        Ok(!is_on_the_disk
            && self
                .git()
                .has_reference(&Checkpoint::BeforeRemoval.reference(task))?)
    }

    pub fn uncommitted_work_saved_before_the_removal(
        &self,
        task: u64,
    ) -> Result<Option<String>, CopyError> {
        let reference = Checkpoint::BeforeRemoval.reference(task);
        if !self.git().has_reference(&reference)? {
            return Ok(None);
        }
        let holds_only_what_is_committed =
            self.git().tree_of(&reference)? == self.git().tree_of(&format!("{reference}^"))?;
        Ok((!holds_only_what_is_committed).then_some(reference))
    }

    pub fn has_checkpoint(&self, reference: &str) -> Result<bool, CopyError> {
        self.git().has_reference(reference)
    }

    pub fn refuse_a_checkpoint_the_branch_has_left_behind(
        &self,
        reference: &str,
        branch: &str,
    ) -> Result<(), CopyError> {
        if !self.has_checkpoint(reference)? {
            return Err(CopyError::CheckpointNotFound {
                reference: reference.to_owned(),
            });
        }
        let last_commit = LocalBranch::named(branch).last_commit_in(&self.git())?;
        if last_commit != self.git().commit_under(reference)? {
            return Err(CopyError::BranchMovedSinceTheCheckpoint {
                reference: reference.to_owned(),
            });
        }
        Ok(())
    }

    fn start_point(&self) -> &str {
        self.settings.base().unwrap_or(BRANCH_OF_THE_MAIN_COPY)
    }

    fn git(&self) -> Git<'_> {
        Git::in_directory(&self.repository)
    }

    fn is_the_main_branch(&self, branch: &str) -> Result<bool, CopyError> {
        let main_branch = self.main_branch()?;
        Ok(main_branch.as_deref().and_then(name_without_its_place) == Some(branch))
    }

    fn resolved_repository(&self) -> Result<PathBuf, CopyError> {
        self.repository
            .canonicalize()
            .map_err(CopyError::io(&self.repository))
    }

    fn directory_for_a_copy(
        &self,
        task: u64,
        commit_of_the_copy: &str,
    ) -> Result<PathBuf, CopyError> {
        let root = self.prepared_root(commit_of_the_copy)?;
        Ok(root.join(format!("{}-{task}", self.project)))
    }

    fn worktrees(&self) -> Result<String, CopyError> {
        self.git().output_of(&[
            "-c",
            LETTERS_OF_ANY_LANGUAGE_AS_THEY_ARE,
            "worktree",
            "list",
            "--porcelain",
        ])
    }

    fn worktree_at(&self, directory: &Path) -> Result<Option<String>, CopyError> {
        Ok(self
            .worktrees()?
            .split("\n\n")
            .find(|worktree| directory_of(worktree) == Some(directory))
            .map(str::to_owned))
    }

    fn prepared_root(&self, commit_of_the_copy: &str) -> Result<PathBuf, CopyError> {
        let repository = self.resolved_repository()?;
        let root = resolved(&self.root)?;
        if root.starts_with(&repository) {
            return Err(CopyError::CopiesInsideRepository { root, repository });
        }
        for (key, paths) in [
            ("share", self.settings.share()),
            ("copy", self.settings.copy()),
        ] {
            self.refuse_unusable(key, paths, &repository, commit_of_the_copy)?;
        }
        fs::create_dir_all(&root).map_err(CopyError::io(&root))?;
        Ok(root)
    }

    fn with_paths_outside_git(&self, copy: TaskCopy) -> Result<TaskCopy, CopyError> {
        self.bring_paths_outside_git(copy.directory())?;
        self.exclude_paths_git_does_not_ignore(&copy)?;
        Ok(copy)
    }

    fn bring_paths_outside_git(&self, directory_of_the_copy: &Path) -> Result<(), CopyError> {
        let repository = self.resolved_repository()?;
        for path in self.settings.share() {
            let link = directory_of_the_copy.join(path);
            create_parent_of(&link)?;
            symlink(repository.join(path), &link).map_err(CopyError::io(&link))?;
        }
        for path in self.settings.copy() {
            let destination = directory_of_the_copy.join(path);
            create_parent_of(&destination)?;
            copy_recursively(&repository.join(path), &destination)?;
        }
        Ok(())
    }

    fn refuse_unusable(
        &self,
        key: &'static str,
        paths: &[String],
        repository: &Path,
        commit_of_the_copy: &str,
    ) -> Result<(), CopyError> {
        for path in paths {
            let source = repository.join(path);
            if !source.try_exists().map_err(CopyError::io(&source))? {
                return Err(CopyError::SourceMissing {
                    key,
                    path: path.clone(),
                    repository: repository.to_owned(),
                });
            }
            let tracked_entry = self.git().output_of(&[
                "ls-tree",
                "--name-only",
                commit_of_the_copy,
                "--",
                path,
            ])?;
            if !tracked_entry.is_empty() {
                return Err(CopyError::PathTrackedByRepository {
                    key,
                    path: path.clone(),
                });
            }
        }
        Ok(())
    }

    fn exclude_paths_git_does_not_ignore(&self, copy: &TaskCopy) -> Result<(), CopyError> {
        let directory_shared_by_all_copies = PathBuf::from(copy.git().output_of(&[
            "rev-parse",
            "--path-format=absolute",
            "--git-common-dir",
        ])?);
        let info_directory = directory_shared_by_all_copies.join("info");
        for path in self.settings.share().iter().chain(self.settings.copy()) {
            let ignored = copy
                .git()
                .answers_yes(&["check-ignore", "--quiet", "--", path])?;
            if !ignored {
                append_exclusion(&info_directory, &pattern_matching_only(path))?;
            }
        }
        Ok(())
    }

    fn copy_described_by(&self, worktree: &str, root: &Path) -> Option<TaskCopy> {
        let directory = directory_of(worktree)?;
        if directory.parent() != Some(root) {
            return None;
        }
        let task = directory
            .file_name()?
            .to_str()?
            .strip_prefix(&format!("{}-", self.project))?
            .parse()
            .ok()?;
        let branch = worktree
            .lines()
            .find_map(|line| line.strip_prefix("branch refs/heads/"))
            .map(str::to_owned);
        Some(
            TaskCopy::new(task, directory.to_owned(), branch)
                .with_lock(CopyLock::found_in(worktree)),
        )
    }
}

fn refuse_a_directory_left_on_the_disk(directory: &Path) -> Result<(), CopyError> {
    if directory.try_exists().map_err(CopyError::io(directory))? {
        return Err(CopyError::DirectoryLeftOnTheDisk {
            directory: directory.to_owned(),
        });
    }
    Ok(())
}

fn directory_of(worktree: &str) -> Option<&Path> {
    worktree
        .lines()
        .find_map(|line| line.strip_prefix("worktree "))
        .map(Path::new)
}

fn name_without_its_place(reference: &str) -> Option<&str> {
    reference
        .strip_prefix(PLACE_OF_LOCAL_BRANCHES)
        .or_else(|| name_on_the_remote(reference))
}

fn name_on_the_remote(reference: &str) -> Option<&str> {
    let (_remote, name) = reference
        .strip_prefix(PLACE_OF_REMOTE_BRANCHES)?
        .split_once('/')?;
    Some(name)
}

fn resolved(path: &Path) -> Result<PathBuf, CopyError> {
    let mut names_not_created_yet = Vec::new();
    let mut ancestor = path;
    loop {
        match ancestor.canonicalize() {
            Ok(existing_ancestor) => {
                return Ok(names_not_created_yet
                    .iter()
                    .rev()
                    .fold(existing_ancestor, |resolved, name| resolved.join(name)));
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => {
                let (Some(parent), Some(name)) = (ancestor.parent(), ancestor.file_name()) else {
                    return Err(CopyError::io(path)(source));
                };
                names_not_created_yet.push(name);
                ancestor = parent;
            }
            Err(source) => return Err(CopyError::io(path)(source)),
        }
    }
}

fn create_parent_of(path: &Path) -> Result<(), CopyError> {
    match path.parent() {
        Some(parent) => fs::create_dir_all(parent).map_err(CopyError::io(parent)),
        None => Ok(()),
    }
}

fn copy_recursively(source: &Path, destination: &Path) -> Result<(), CopyError> {
    let metadata = fs::symlink_metadata(source).map_err(CopyError::io(source))?;
    if metadata.is_dir() {
        fs::create_dir_all(destination).map_err(CopyError::io(destination))?;
        for entry in fs::read_dir(source).map_err(CopyError::io(source))? {
            let entry = entry.map_err(CopyError::io(source))?;
            copy_recursively(&entry.path(), &destination.join(entry.file_name()))?;
        }
    } else if metadata.is_symlink() {
        let target = fs::read_link(source).map_err(CopyError::io(source))?;
        symlink(target, destination).map_err(CopyError::io(destination))?;
    } else {
        fs::copy(source, destination).map_err(CopyError::io(destination))?;
    }
    Ok(())
}

fn pattern_matching_only(path: &str) -> String {
    let mut pattern = String::from("/");
    for character in path.chars() {
        if matches!(character, '\\' | '*' | '?' | '[') {
            pattern.push('\\');
        }
        pattern.push(character);
    }
    pattern
}

fn append_exclusion(info_directory: &Path, pattern: &str) -> Result<(), CopyError> {
    let exclude_file = info_directory.join("exclude");
    let mut exclusions = match fs::read_to_string(&exclude_file) {
        Ok(exclusions) => exclusions,
        Err(source) if source.kind() == io::ErrorKind::NotFound => String::new(),
        Err(source) => return Err(CopyError::io(&exclude_file)(source)),
    };
    if !exclusions.is_empty() && !exclusions.ends_with('\n') {
        exclusions.push('\n');
    }
    exclusions.push_str(pattern);
    exclusions.push('\n');
    fs::create_dir_all(info_directory).map_err(CopyError::io(info_directory))?;
    fs::write(&exclude_file, exclusions).map_err(CopyError::io(&exclude_file))
}
