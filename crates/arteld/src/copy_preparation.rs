use artel_core::environment::ListedEnvironment;
use artel_proto::{SavedWork, ShownCopy, UncommittedWork};
use artel_worktree::{CopyError, ProjectCopies, ScriptWatch, TaskCopy, UncommittedChanges};

use crate::branch_for_the_copy::BranchForTheCopy;
use crate::finished_copy_script::FinishedCopyScript;

pub struct CopyPreparation {
    pub replaced_copy_is_gone: bool,
    pub copy_new_to_the_journal: Option<ShownCopy>,
    pub setup: FinishedCopyScript,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CopyInTheJournal {
    Recorded,
    Missing,
}

impl CopyPreparation {
    pub fn of(
        copies: &ProjectCopies,
        task: u64,
        branch: &BranchForTheCopy,
        copy_in_the_journal: CopyInTheJournal,
        environment: &ListedEnvironment,
        watch: &impl ScriptWatch,
    ) -> Self {
        let replaced_copy_is_gone = match remove_the_copy_to_replace(copies, branch) {
            Ok(is_gone) => is_gone,
            Err(failure) => {
                return Self {
                    replaced_copy_is_gone: false,
                    copy_new_to_the_journal: None,
                    setup: FinishedCopyScript::that_could_not_run(format!(
                        "the working copy of the earlier task could not be removed: {failure}"
                    )),
                };
            }
        };
        let (copy, copy_new_to_the_journal) =
            match copy_of(copies, task, branch, copy_in_the_journal) {
                Ok(found_or_created) => found_or_created,
                Err(failure) => {
                    return Self {
                        replaced_copy_is_gone,
                        copy_new_to_the_journal: None,
                        setup: FinishedCopyScript::that_could_not_run(format!(
                            "the working copy could not be created: {failure}"
                        )),
                    };
                }
            };
        Self {
            replaced_copy_is_gone,
            copy_new_to_the_journal,
            setup: FinishedCopyScript::of(&copy, copies.setup(), environment, watch)
                .unwrap_or_else(|failure| {
                    FinishedCopyScript::that_could_not_run(format!(
                        "setup could not run: {failure}"
                    ))
                }),
        }
    }
}

fn remove_the_copy_to_replace(
    copies: &ProjectCopies,
    branch: &BranchForTheCopy,
) -> Result<bool, CopyError> {
    let BranchForTheCopy::Existing {
        continues: Some(continued_task),
        ..
    } = branch
    else {
        return Ok(false);
    };
    let task_with_the_copy = continued_task.task_with_the_copy();
    match &continued_task.saved_work {
        Some(saved_work) => {
            copies.remove_if_saved_in(&saved_work.checkpoint, task_with_the_copy)?;
        }
        None => copies.remove_if_present(task_with_the_copy, UncommittedChanges::Keep)?,
    }
    Ok(true)
}

fn copy_of(
    copies: &ProjectCopies,
    task: u64,
    branch: &BranchForTheCopy,
    copy_in_the_journal: CopyInTheJournal,
) -> Result<(TaskCopy, Option<ShownCopy>), CopyError> {
    let copy = match copies.of_task(task)? {
        Some(copy_left_by_an_earlier_preparation) => copy_left_by_an_earlier_preparation,
        None => match branch {
            BranchForTheCopy::New { title } => copies.create(task, title)?,
            BranchForTheCopy::Existing { name, .. } => {
                copies.create_on_existing_branch(task, name)?
            }
        },
    };
    if copy_in_the_journal == CopyInTheJournal::Recorded {
        return Ok((copy, None));
    }
    if let Some(checkpoint) = checkpoint_with_files_to_lay_out(branch) {
        copy.lay_out_the_files_of(checkpoint)?;
    }
    let Some(branch) = copy.branch() else {
        return Err(CopyError::NoCopyOfTask { task });
    };
    let shown_copy = ShownCopy {
        directory: copy.directory().display().to_string(),
        branch: branch.to_owned(),
        base: copy.head_commit()?,
        base_branch: copies.main_branch()?,
    };
    Ok((copy, Some(shown_copy)))
}

fn checkpoint_with_files_to_lay_out(branch: &BranchForTheCopy) -> Option<&str> {
    let BranchForTheCopy::Existing {
        continues: Some(continued_task),
        ..
    } = branch
    else {
        return None;
    };
    match &continued_task.saved_work {
        Some(SavedWork {
            checkpoint,
            uncommitted: UncommittedWork::CarriedOver,
        }) => Some(checkpoint),
        _ => None,
    }
}
