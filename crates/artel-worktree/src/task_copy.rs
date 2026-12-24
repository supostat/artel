use std::fs;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::git::Git;
use super::{Checkpoint, CommandOutput, CopyError, ScriptOutcome, ScriptWatch};

const CHECKPOINT_AUTHOR_NAME: &str = "checkpoint";
const CHECKPOINT_AUTHOR_EMAIL: &str = "checkpoint@localhost";
const OWN_PROCESS_GROUP: i32 = 0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskCopy {
    task: u64,
    directory: PathBuf,
    branch: Option<String>,
}

impl TaskCopy {
    pub(crate) fn new(task: u64, directory: PathBuf, branch: Option<String>) -> Self {
        Self {
            task,
            directory,
            branch,
        }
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

    pub fn has_uncommitted_changes(&self) -> Result<bool, CopyError> {
        let changes =
            self.git()
                .output_of(&["status", "--porcelain", "--untracked-files=normal"])?;
        Ok(!changes.is_empty())
    }

    pub fn run_script(
        &self,
        commands: &[String],
        watch: &impl ScriptWatch,
    ) -> Result<ScriptOutcome, CopyError> {
        let mut output = String::new();
        for command in commands {
            if watch.stop_is_requested() || watch.time_is_up() {
                return Ok(ScriptOutcome::of_a_stopped_script(
                    watch.time_is_up(),
                    output,
                ));
            }
            output.push_str(&format!("$ {command}\n"));
            let (exit_code, command_output) = self
                .run_through_shell(command, watch)
                .map_err(CopyError::io(&self.directory))?;
            output.push_str(&command_output);
            if !output.ends_with('\n') {
                output.push('\n');
            }
            if exit_code.is_none() {
                return Ok(ScriptOutcome::of_a_stopped_script(
                    watch.time_is_up(),
                    output,
                ));
            }
            if exit_code != Some(0) {
                return Ok(ScriptOutcome::of_a_script_that_ended(exit_code, output));
            }
        }
        Ok(ScriptOutcome::of_a_script_that_ended(Some(0), output))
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
        let commit = self
            .git()
            .with_variable("GIT_AUTHOR_NAME", CHECKPOINT_AUTHOR_NAME)
            .with_variable("GIT_AUTHOR_EMAIL", CHECKPOINT_AUTHOR_EMAIL)
            .with_variable("GIT_COMMITTER_NAME", CHECKPOINT_AUTHOR_NAME)
            .with_variable("GIT_COMMITTER_EMAIL", CHECKPOINT_AUTHOR_EMAIL)
            .output_of(&arguments)?;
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
        let reference = checkpoint.reference(self.task);
        if !self.reference_exists(&reference)? {
            return Err(CopyError::CheckpointNotFound { reference });
        }
        self.refuse_a_branch_open_elsewhere(branch_of_the_task)?;
        let branch_reference = reference_of_branch(branch_of_the_task);
        let commit_before_the_restore =
            self.save_checkpoint_before_restore(restoring_event, &branch_reference)?;
        self.git()
            .output_of(&["read-tree", "--reset", "-u", &reference])?;
        self.git()
            .output_of(&["clean", "--force", "-d", "--quiet"])?;
        self.git()
            .output_of(&["symbolic-ref", "HEAD", &branch_reference])?;
        let commit_under_the_checkpoint = format!("{reference}^");
        self.git()
            .output_of(&["reset", "--quiet", "--mixed", &commit_under_the_checkpoint])?;
        Ok(commit_before_the_restore)
    }

    pub(crate) fn git(&self) -> Git<'_> {
        Git::in_directory(&self.directory)
    }

    fn save_checkpoint_before_restore(
        &self,
        restoring_event: u64,
        branch_reference: &str,
    ) -> Result<String, CopyError> {
        let checkpoint = Checkpoint::BeforeRestore {
            event: restoring_event,
        };
        if !self.reference_exists(branch_reference)? {
            return self.save_checkpoint(checkpoint);
        }
        let last_commit_of_the_branch = self.git().output_of(&["rev-parse", branch_reference])?;
        if last_commit_of_the_branch == self.head_commit()? {
            return self.save_checkpoint(checkpoint);
        }
        self.save_checkpoint_above(checkpoint, &["HEAD", &last_commit_of_the_branch])
    }

    fn reference_exists(&self, reference: &str) -> Result<bool, CopyError> {
        self.git()
            .answers_yes(&["show-ref", "--verify", "--quiet", reference])
    }

    fn refuse_a_branch_open_elsewhere(&self, branch: &str) -> Result<(), CopyError> {
        let directory_with_the_branch = PathBuf::from(self.git().output_of(&[
            "for-each-ref",
            "--format=%(worktreepath)",
            &reference_of_branch(branch),
        ])?);
        let is_open_elsewhere = !directory_with_the_branch.as_os_str().is_empty()
            && directory_with_the_branch != self.directory;
        if is_open_elsewhere {
            return Err(CopyError::BranchOpenElsewhere {
                branch: branch.to_owned(),
                directory: directory_with_the_branch,
            });
        }
        Ok(())
    }

    fn tree_of_the_files_as_they_are(&self) -> Result<String, CopyError> {
        let scratch_directory =
            tempfile::tempdir().map_err(CopyError::io(&std::env::temp_dir()))?;
        let scratch_index = scratch_directory.path().join("index");
        let index_of_the_copy = PathBuf::from(self.git().output_of(&[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "index",
        ])?);
        fs::copy(&index_of_the_copy, &scratch_index).map_err(CopyError::io(&index_of_the_copy))?;
        let git_on_scratch_index = self.git().with_variable("GIT_INDEX_FILE", &scratch_index);
        self.reveal_files_hidden_from_git(&git_on_scratch_index)?;
        git_on_scratch_index.output_of(&["add", "--all"])?;
        git_on_scratch_index.output_of(&["write-tree"])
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

    fn run_through_shell(
        &self,
        command: &str,
        watch: &impl ScriptWatch,
    ) -> io::Result<(Option<i32>, String)> {
        let output = CommandOutput::new()?;
        let mut running_command = Command::new("sh")
            .arg("-c")
            .arg(command)
            .current_dir(&self.directory)
            .process_group(OWN_PROCESS_GROUP)
            .stdin(Stdio::null())
            .stdout(output.writer()?)
            .stderr(output.writer()?)
            .spawn()?;
        watch.command_started(running_command.id());
        let exit_status = running_command.wait();
        watch.command_ended();
        Ok((exit_status?.code(), output.written_so_far()?))
    }
}

fn reference_of_branch(branch: &str) -> String {
    format!("refs/heads/{branch}")
}
