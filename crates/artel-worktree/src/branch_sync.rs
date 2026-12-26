use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::ended_command::EndedCommand;
use super::git::Git;
use super::{Checkpoint, CopyError, ScriptWatch, SyncMethod, SyncOutcome, TaskCopy, UndoneSync};

const LANGUAGE_OF_THE_OUTPUT: &str = "C";
const START_OF_AN_ADVICE: &str = "hint:";

pub struct BranchSync<'copy> {
    copy: &'copy TaskCopy,
    branch_of_the_task: &'copy str,
    after_event: u64,
}

impl<'copy> BranchSync<'copy> {
    pub fn new(copy: &'copy TaskCopy, branch_of_the_task: &'copy str, after_event: u64) -> Self {
        Self {
            copy,
            branch_of_the_task,
            after_event,
        }
    }

    pub fn run(
        &self,
        method: SyncMethod,
        main_commit: &str,
        watch: &impl ScriptWatch,
    ) -> Result<SyncOutcome, CopyError> {
        if self.copy.current_branch()?.as_deref() != Some(self.branch_of_the_task) {
            return Err(CopyError::NotOnBranchOfTask {
                branch: self.branch_of_the_task.to_owned(),
            });
        }
        if watch.stop_is_requested() {
            return Ok(SyncOutcome::Stopped);
        }
        self.copy.save_checkpoint(self.point_before_the_sync())?;
        let mut command = self
            .git_of_the_last_committer(method)?
            .command(&method.git_arguments(main_commit));
        let EndedCommand { exit_code, output } =
            EndedCommand::of(&mut command, watch).map_err(CopyError::io(self.copy.directory()))?;
        if exit_code == Some(0) {
            return Ok(SyncOutcome::Synchronized {
                commit: self.copy.head_commit()?,
            });
        }
        let conflicting_files = self.conflicting_files()?;
        let git_was_killed = exit_code.is_none();
        if git_was_killed {
            self.undo_after_killed_git()?;
        } else {
            self.return_to_the_point()?;
        }
        if git_was_killed && watch.stop_is_requested() {
            return Ok(SyncOutcome::Stopped);
        }
        Ok(SyncOutcome::Undone(UndoneSync {
            conflicting_files,
            timed_out: git_was_killed && watch.time_is_up(),
            output: without_the_advice_of_git(&output),
        }))
    }

    pub fn undo_after_killed_git(&self) -> Result<(), CopyError> {
        self.remove_locks_of_killed_git()?;
        self.return_to_the_point()
    }

    fn return_to_the_point(&self) -> Result<(), CopyError> {
        self.copy.restore(
            self.point_before_the_sync(),
            self.after_event,
            self.branch_of_the_task,
        )?;
        Ok(())
    }

    fn point_before_the_sync(&self) -> Checkpoint {
        Checkpoint::BeforeSync {
            after_event: self.after_event,
        }
    }

    fn git_of_the_last_committer(&self, method: SyncMethod) -> Result<Git<'copy>, CopyError> {
        let [name, email] = ["%cn", "%ce"].map(|field| {
            self.copy.git().output_of(&[
                "log",
                "--no-show-signature",
                "-1",
                &format!("--format={field}"),
            ])
        });
        let (name, email) = (name?, email?);
        let git = self
            .copy
            .git()
            .with_variable("LC_ALL", LANGUAGE_OF_THE_OUTPUT)
            .with_variable("GIT_COMMITTER_NAME", &name)
            .with_variable("GIT_COMMITTER_EMAIL", &email);
        Ok(match method {
            SyncMethod::Rebase => git,
            SyncMethod::Merge => git
                .with_variable("GIT_AUTHOR_NAME", &name)
                .with_variable("GIT_AUTHOR_EMAIL", &email),
        })
    }

    fn conflicting_files(&self) -> Result<Vec<String>, CopyError> {
        let unmerged_entries = self
            .copy
            .git()
            .output_of(&["ls-files", "--unmerged", "-z"])?;
        let mut conflicting_files: Vec<String> = unmerged_entries
            .split_terminator('\0')
            .filter_map(|entry| entry.split_once('\t'))
            .map(|(_, file)| file.to_owned())
            .collect();
        conflicting_files.dedup();
        Ok(conflicting_files)
    }

    fn remove_locks_of_killed_git(&self) -> Result<(), CopyError> {
        let git_directory = PathBuf::from(
            self.copy
                .git()
                .output_of(&["rev-parse", "--absolute-git-dir"])?,
        );
        for entry in fs::read_dir(&git_directory).map_err(CopyError::io(&git_directory))? {
            let file = entry.map_err(CopyError::io(&git_directory))?.path();
            if file.extension() == Some(OsStr::new("lock")) {
                remove_if_present(&file)?;
            }
        }
        remove_if_present(Path::new(&self.copy.git().output_of(&[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            &format!("refs/heads/{}.lock", self.branch_of_the_task),
        ])?))
    }
}

fn remove_if_present(file: &Path) -> Result<(), CopyError> {
    match fs::remove_file(file) {
        Err(source) if source.kind() != io::ErrorKind::NotFound => Err(CopyError::io(file)(source)),
        _ => Ok(()),
    }
}

fn without_the_advice_of_git(output: &str) -> String {
    output
        .split_inclusive('\n')
        .filter(|line| !line.starts_with(START_OF_AN_ADVICE))
        .collect()
}
