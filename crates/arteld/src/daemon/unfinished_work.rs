use artel_proto::{ContinuedTask, EventKind, SavedWork, TaskAddress, UncommittedWork};
use artel_worktree::{Checkpoint, TaskCopy};

use super::Daemon;
use crate::daemon_error::DaemonError;

impl Daemon {
    pub(super) fn copy_with_the_work_of(
        &self,
        task: &TaskAddress,
    ) -> Result<Option<TaskCopy>, DaemonError> {
        let copies = self.copies_of(&task.project)?;
        if let Some(continued_task) = self.run(task)?.history.takeover_not_finished()
            && let Some(copy_not_replaced_yet) =
                copies.of_task(continued_task.task_with_the_copy())?
        {
            return Ok(Some(copy_not_replaced_yet));
        }
        Ok(copies.of_task(task.task)?)
    }

    pub(super) fn refuse_a_copy_that_cannot_be_replaced(
        &self,
        task: &TaskAddress,
        copy: Option<&TaskCopy>,
        branch: &str,
        discard_changes: bool,
    ) -> Result<(), DaemonError> {
        self.copies_of(&task.project)?
            .refuse_a_branch_unfit_for_a_copy(branch, copy)?;
        match copy {
            Some(copy) if !discard_changes && copy.is_on_the_disk()? => copy
                .refuse_files_that_cannot_be_carried_over(branch)
                .map_err(|obstacle| DaemonError::WorkNotCarriedOver {
                    task: task.clone(),
                    obstacle,
                }),
            _ => Ok(()),
        }
    }

    pub(super) fn save_the_work_of(
        &self,
        task: &TaskAddress,
        copy: Option<TaskCopy>,
        branch: &str,
        discard_changes: bool,
    ) -> Result<Option<SavedWork>, DaemonError> {
        let copy_on_the_disk = match copy {
            Some(copy) if copy.is_on_the_disk()? => Some(copy),
            _ => None,
        };
        let Some(copy) = copy_on_the_disk else {
            return self.work_saved_before_the_copy_was_gone(task, branch, discard_changes);
        };
        let event = self.journal(&task.project)?.number_of_the_next_event()?;
        if let Some(SavedWork {
            checkpoint,
            uncommitted: UncommittedWork::CarriedOver,
        }) = &self.work_on_its_way_to(task)?
            && copy.task() == task.task
        {
            copy.save_checkpoint(Checkpoint::BeforeRestore { event })?;
            if discard_changes {
                copy.lay_out_the_files_over_any_commit(checkpoint)?;
            } else {
                copy.lay_out_the_files_of(checkpoint).map_err(|obstacle| {
                    DaemonError::WorkNotCarriedOver {
                        task: task.clone(),
                        obstacle,
                    }
                })?;
            }
        }
        let checkpoint = Checkpoint::BeforeReopening { event };
        copy.save_checkpoint(checkpoint)?;
        let uncommitted = if !copy.has_uncommitted_changes()? {
            UncommittedWork::Absent
        } else if discard_changes {
            UncommittedWork::LeftInTheCheckpoint
        } else {
            UncommittedWork::CarriedOver
        };
        Ok(Some(SavedWork {
            checkpoint: checkpoint.reference(copy.task()),
            uncommitted,
        }))
    }

    fn work_saved_before_the_copy_was_gone(
        &self,
        task: &TaskAddress,
        branch: &str,
        discard_changes: bool,
    ) -> Result<Option<SavedWork>, DaemonError> {
        let Some(saved_work) = self.last_work_saved_for(task)? else {
            return Ok(None);
        };
        let copies = self.copies_of(&task.project)?;
        if discard_changes {
            let is_still_saved = copies.has_checkpoint(&saved_work.checkpoint)?;
            return Ok(is_still_saved.then_some(SavedWork {
                uncommitted: UncommittedWork::LeftInTheCheckpoint,
                ..saved_work
            }));
        }
        if saved_work.uncommitted == UncommittedWork::CarriedOver {
            copies
                .refuse_a_checkpoint_the_branch_has_left_behind(&saved_work.checkpoint, branch)
                .map_err(|obstacle| DaemonError::SavedWorkNotBroughtBack {
                    task: task.clone(),
                    obstacle,
                })?;
        }
        Ok(Some(saved_work))
    }

    fn last_work_saved_for(&self, task: &TaskAddress) -> Result<Option<SavedWork>, DaemonError> {
        let history = &self.run(task)?.history;
        let task_with_the_copy = TaskAddress {
            project: task.project.clone(),
            task: history
                .takeover_not_finished()
                .map_or(task.task, ContinuedTask::task_with_the_copy),
        };
        let removal_since_the_creation = self
            .run(&task_with_the_copy)?
            .history
            .removal_by_term()
            .filter(|removal| removal.event > history.created_by_event());
        match removal_since_the_creation {
            Some(removal) => {
                Ok(removal
                    .removed_copy
                    .checkpoint
                    .clone()
                    .map(|checkpoint| SavedWork {
                        checkpoint,
                        uncommitted: UncommittedWork::CarriedOver,
                    }))
            }
            None => self.work_on_its_way_to(task),
        }
    }

    fn work_on_its_way_to(&self, task: &TaskAddress) -> Result<Option<SavedWork>, DaemonError> {
        Ok(self
            .run(task)?
            .history
            .takeover_not_finished()
            .and_then(|continued_task| continued_task.saved_work.clone())
            .filter(|saved_work| saved_work.uncommitted != UncommittedWork::Absent))
    }

    pub(super) fn record_the_removal_of_the_copy_replaced_by(
        &mut self,
        task: &TaskAddress,
    ) -> Result<(), DaemonError> {
        let Some(continued_task) = self.run(task)?.history.continues() else {
            return Ok(());
        };
        let task_with_the_copy = TaskAddress {
            project: task.project.clone(),
            task: continued_task.task_with_the_copy(),
        };
        let Some(copy_in_the_journal) = self.run(&task_with_the_copy)?.history.copy() else {
            return Ok(());
        };
        let copy_removed = self.occurrence_of_task(
            &task_with_the_copy,
            EventKind::CopyRemoved {
                directory: copy_in_the_journal.directory.clone(),
                after_days: None,
                checkpoint: None,
            },
        )?;
        self.record(&task.project, copy_removed, None)?;
        Ok(())
    }

    pub(super) fn record_the_copies_replaced_before_the_stop(&mut self) {
        let tasks_closed_during_the_takeover: Vec<TaskAddress> = self
            .tasks
            .iter()
            .filter(|(task, run)| {
                run.state.outcome().is_some()
                    && run.history.takeover_not_finished().is_some()
                    && !self
                        .start_of_work_in(&task.project)
                        .waits_for_an_answer_about_the_event(run.history.created_by_event())
            })
            .map(|(task, _)| task.clone())
            .collect();
        for task in &tasks_closed_during_the_takeover {
            if let Err(failure) = self.record_the_replaced_copy_when_it_is_gone(task) {
                eprintln!(
                    "arteld: the copy that task {task} was to replace could not be looked for: \
                     {failure}"
                );
            }
        }
    }

    fn record_the_replaced_copy_when_it_is_gone(
        &mut self,
        task: &TaskAddress,
    ) -> Result<(), DaemonError> {
        let task_with_the_copy = self
            .run(task)?
            .history
            .takeover_not_finished()
            .map(ContinuedTask::task_with_the_copy);
        match task_with_the_copy {
            Some(task_with_the_copy)
                if self
                    .copies_of(&task.project)?
                    .of_task(task_with_the_copy)?
                    .is_none() =>
            {
                self.record_the_removal_of_the_copy_replaced_by(task)
            }
            _ => Ok(()),
        }
    }
}
