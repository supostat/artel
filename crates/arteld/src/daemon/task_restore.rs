use std::thread;

use artel_core::task::TaskCommand;
use artel_proto::{
    EventKind, ReasonToLeaveTheStack, ResponseError, Restoration, RestorePoint, StackFate,
    StackMoment, TaskAddress, TaskRestore,
};
use artel_worktree::{Checkpoint, CopyError, TaskCopy};

use super::task_execution::copy_of_task;
use super::{Answer, Daemon};
use crate::command_list_run::wait_for_the_end_of;
use crate::daemon_error::DaemonError;
use crate::task_run::Work;
use crate::work_report::{WorkNews, WorkReport};

impl Daemon {
    pub(super) fn restore_task(
        &mut self,
        task_restore: &TaskRestore,
    ) -> Result<Answer, ResponseError> {
        let task = TaskAddress {
            project: task_restore.project.clone(),
            task: task_restore.task,
        };
        let point = task_restore.to;
        let run = self.run(&task)?;
        run.state.refuse_a_restore().map_err(DaemonError::from)?;
        self.refuse_a_task_with_unfinished_work_of_an_unverified_line(&task)?;
        if run.has_a_turn_or_work_in_progress() {
            return Err(DaemonError::TaskIsBusy { task }.into());
        }
        let stack_to_return = run
            .state
            .stack_state_at(point)
            .map(|stack_state| stack_state.moment.clone());
        let branch = self.branch_of_the_copy(&task)?;
        let Some(copy) = self
            .copies_of(&task.project)?
            .of_task(task.task)
            .map_err(DaemonError::from)?
        else {
            return Err(DaemonError::NoWorkingCopy { task }.into());
        };
        let restoration = match stack_to_return {
            Ok(moment) => {
                copy.refuse_a_restore(checkpoint_at(point), &branch)
                    .map_err(DaemonError::from)?;
                self.begin_the_restore_with_the_stack(&task, point, moment)?
            }
            Err(reason) => self.restore_the_files_alone(&task, &copy, &branch, point, reason)?,
        };
        Answer::of(restoration)
    }

    fn begin_the_restore_with_the_stack(
        &mut self,
        task: &TaskAddress,
        point: RestorePoint,
        moment: StackMoment,
    ) -> Result<Restoration, DaemonError> {
        let restoring_event = self.journal(&task.project)?.number_of_the_next_event()?;
        self.handle(task, TaskCommand::RequestRestore { to: point }, None)?;
        self.let_the_task_move_again(task);
        Ok(restoration_of(
            task,
            point,
            restoring_event,
            StackFate::Returning { to: moment },
        ))
    }

    fn restore_the_files_alone(
        &mut self,
        task: &TaskAddress,
        copy: &TaskCopy,
        branch: &str,
        point: RestorePoint,
        reason: ReasonToLeaveTheStack,
    ) -> Result<Restoration, DaemonError> {
        let saving_event = self.journal(&task.project)?.number_of_the_next_event()?;
        let commit_before_the_restore = copy.restore(checkpoint_at(point), saving_event, branch)?;
        let restoration =
            restoration_of(task, point, saving_event, StackFate::LeftAsItWas { reason });
        for restored in [
            EventKind::CheckpointSaved {
                reference: restoration.saved_before_the_restore.clone(),
                commit: Some(commit_before_the_restore),
            },
            EventKind::CheckpointRestored {
                reference: restoration.restored.clone(),
            },
        ] {
            self.record_about_the_task(task, restored)?;
        }
        self.record_what_follows_from_the_journal(task)?;
        self.drive(task);
        Ok(restoration)
    }

    pub(super) fn return_files(
        &mut self,
        task: &TaskAddress,
        restore: u64,
        to: RestorePoint,
    ) -> Result<(), DaemonError> {
        let copies = self.copies_of(&task.project)?;
        let branch = self.branch_of_the_copy(task)?;
        let reports = self.reports.clone();
        let run = self.run_mut(task)?;
        run.work = Some(Work::ReturningFiles);
        let last_command_list = run.last_command_list.take();
        let task = task.clone();
        thread::spawn(move || {
            wait_for_the_end_of(last_command_list);
            let report = |news| {
                let _daemon_may_be_stopping = reports.send(WorkReport {
                    task: task.clone(),
                    news,
                });
            };
            let returned = copy_of_task(&copies, task.task).and_then(|copy| {
                copy.refuse_a_restore(checkpoint_at(to), &branch)?;
                let commit = copy.save_checkpoint_before_restore_once(restore, &branch)?;
                report(WorkNews::PreviousFilesKept { restore, commit });
                copy.return_files_to(checkpoint_at(to), &branch)
            });
            report(WorkNews::FilesReturned {
                restore,
                to,
                returned: returned.map_err(|failure: CopyError| failure.to_string()),
            });
        });
        Ok(())
    }

    pub(super) fn take_kept_previous_files(
        &mut self,
        task: &TaskAddress,
        restore: u64,
        commit: String,
    ) -> Result<(), DaemonError> {
        if self
            .run(task)?
            .state
            .has_kept_the_previous_files_of(restore)
        {
            return Ok(());
        }
        let checkpoint_saved = EventKind::CheckpointSaved {
            reference: Checkpoint::BeforeRestore { event: restore }.reference(task.task),
            commit: Some(commit),
        };
        self.record_about_the_task(task, checkpoint_saved)
    }

    pub(super) fn take_returned_files(
        &mut self,
        task: &TaskAddress,
        restore: u64,
        to: RestorePoint,
        returned: Result<(), String>,
    ) -> Result<(), DaemonError> {
        let run = self.run_mut(task)?;
        run.work
            .take_if(|work| matches!(work, Work::ReturningFiles));
        let is_awaited = run.state.returns_the_files_of(restore);
        match returned {
            Ok(()) => {
                let checkpoint_restored = EventKind::CheckpointRestored {
                    reference: checkpoint_at(to).reference(task.task),
                };
                self.record_about_the_task(task, checkpoint_restored)?;
                self.record_what_follows_from_the_journal(task)
            }
            Err(failure) if is_awaited => {
                self.handle(
                    task,
                    TaskCommand::RecordFilesNotReturned,
                    Some(failure.as_bytes()),
                )?;
                Ok(())
            }
            Err(_) => Ok(()),
        }
    }

    fn record_about_the_task(
        &mut self,
        task: &TaskAddress,
        kind: EventKind,
    ) -> Result<(), DaemonError> {
        let occurrence = self.occurrence_of_task(task, kind)?;
        self.record(&task.project, occurrence, None)?;
        Ok(())
    }

    fn branch_of_the_copy(&self, task: &TaskAddress) -> Result<String, DaemonError> {
        self.run(task)?
            .history
            .copy()
            .map(|copy| copy.branch.clone())
            .ok_or_else(|| DaemonError::NoWorkingCopy { task: task.clone() })
    }
}

fn restoration_of(
    task: &TaskAddress,
    point: RestorePoint,
    saving_event: u64,
    stack: StackFate,
) -> Restoration {
    Restoration {
        restored: checkpoint_at(point).reference(task.task),
        saved_before_the_restore: Checkpoint::BeforeRestore {
            event: saving_event,
        }
        .reference(task.task),
        saving_event,
        stack: Some(stack),
    }
}

fn checkpoint_at(point: RestorePoint) -> Checkpoint {
    match point {
        RestorePoint::BeforeTurn(turn) => Checkpoint::BeforeTurn { turn },
        RestorePoint::BeforeRestore(event) => Checkpoint::BeforeRestore { event },
    }
}
