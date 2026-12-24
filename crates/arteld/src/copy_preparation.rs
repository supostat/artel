use artel_proto::ShownCopy;
use artel_worktree::{CopyError, ProjectCopies, ScriptOutcome, ScriptWatch, TaskCopy};

pub struct CopyPreparation {
    pub created: Option<ShownCopy>,
    pub setup: Result<ScriptOutcome, String>,
}

impl CopyPreparation {
    pub fn of(copies: &ProjectCopies, task: u64, title: &str, watch: &impl ScriptWatch) -> Self {
        let (copy, created) = match copy_of(copies, task, title) {
            Ok(found_or_created) => found_or_created,
            Err(failure) => {
                return Self {
                    created: None,
                    setup: Err(format!("the working copy could not be created: {failure}")),
                };
            }
        };
        Self {
            created,
            setup: copy
                .run_script(copies.setup(), watch)
                .map_err(|failure| format!("setup could not run: {failure}")),
        }
    }
}

fn copy_of(
    copies: &ProjectCopies,
    task: u64,
    title: &str,
) -> Result<(TaskCopy, Option<ShownCopy>), CopyError> {
    if let Some(copy_left_by_an_earlier_preparation) = copies.of_task(task)? {
        return Ok((copy_left_by_an_earlier_preparation, None));
    }
    let copy = copies.create(task, title)?;
    let Some(branch) = copy.branch() else {
        return Err(CopyError::NoCopyOfTask { task });
    };
    let created = ShownCopy {
        directory: copy.directory().display().to_string(),
        branch: branch.to_owned(),
        base: copy.head_commit()?,
    };
    Ok((copy, Some(created)))
}
