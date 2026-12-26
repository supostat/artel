use artel_proto::ShownCopy;
use artel_worktree::{
    CopyError, ProjectCopies, ScriptOutcome, ScriptWatch, TaskCopy, UncommittedChanges,
};

use crate::branch_for_the_copy::BranchForTheCopy;

pub struct CopyPreparation {
    pub replaced_copy_is_gone: bool,
    pub copy_new_to_the_journal: Option<ShownCopy>,
    pub setup: Result<ScriptOutcome, String>,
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
        watch: &impl ScriptWatch,
    ) -> Self {
        let replaced_copy_is_gone = match remove_the_copy_to_replace(copies, branch) {
            Ok(is_gone) => is_gone,
            Err(failure) => {
                return Self {
                    replaced_copy_is_gone: false,
                    copy_new_to_the_journal: None,
                    setup: Err(format!(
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
                        setup: Err(format!("the working copy could not be created: {failure}")),
                    };
                }
            };
        Self {
            replaced_copy_is_gone,
            copy_new_to_the_journal,
            setup: copy
                .run_script(copies.setup(), watch)
                .map_err(|failure| format!("setup could not run: {failure}")),
        }
    }
}

fn remove_the_copy_to_replace(
    copies: &ProjectCopies,
    branch: &BranchForTheCopy,
) -> Result<bool, CopyError> {
    let BranchForTheCopy::Existing {
        task_with_the_copy_to_replace: Some(earlier_task),
        ..
    } = branch
    else {
        return Ok(false);
    };
    copies.remove_if_present(*earlier_task, UncommittedChanges::Keep)?;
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
