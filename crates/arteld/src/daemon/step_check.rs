use std::thread;

use artel_core::task::TaskCommand;
use artel_proto::{EventKind, TaskAddress};
use artel_worktree::{Checkpoint, CopyError, TaskCopy};

use super::Daemon;
use super::command_lists::occurrence_that_came_late;
use super::task_execution::copy_of_task;
use crate::checked_step::CheckedStep;
use crate::daemon_error::DaemonError;
use crate::task_run::Work;
use crate::work_report::{WorkNews, WorkReport};

impl Daemon {
    pub(super) fn check_step(
        &mut self,
        task: &TaskAddress,
        comparison_point: Option<String>,
        protected_paths: Vec<String>,
    ) -> Result<(), DaemonError> {
        let copies = self.copies_of(&task.project)?;
        let after_event = self.journal(&task.project)?.last_sequence_number();
        let reports = self.reports.clone();
        self.run_mut(task)?.work = Some(Work::CheckingStep { after_event });
        let task = task.clone();
        thread::spawn(move || {
            let checked_step = copy_of_task(&copies, task.task)
                .and_then(|copy| {
                    compare(
                        &copy,
                        Checkpoint::OfStepCheck { after_event },
                        comparison_point.as_deref(),
                        &protected_paths,
                    )
                })
                .map_err(|failure| failure.to_string());
            let _daemon_may_be_stopping = reports.send(WorkReport {
                task,
                news: WorkNews::StepChecked {
                    after_event,
                    checked_step,
                },
            });
        });
        Ok(())
    }

    pub(super) fn take_checked_step(
        &mut self,
        task: &TaskAddress,
        after_event: u64,
        checked_step: Result<CheckedStep, String>,
    ) -> Result<(), DaemonError> {
        let run = self.run_mut(task)?;
        let is_awaited = matches!(
            run.work,
            Some(Work::CheckingStep { after_event: awaited }) if awaited == after_event
        );
        if is_awaited {
            run.work = None;
            let CheckedStep {
                commit,
                protected_files,
            } = checked_step.map_err(|failure| DaemonError::StepNotChecked {
                task: task.clone(),
                failure,
            })?;
            self.handle(
                task,
                TaskCommand::RecordStepCheck {
                    commit,
                    protected_files,
                },
                None,
            )?;
        } else if let Ok(CheckedStep {
            commit,
            protected_files,
        }) = checked_step
        {
            self.record(
                &task.project,
                occurrence_that_came_late(
                    task,
                    EventKind::StepChecked {
                        commit,
                        protected_files,
                    },
                ),
                None,
            )?;
        }
        Ok(())
    }
}

fn compare(
    copy: &TaskCopy,
    checkpoint: Checkpoint,
    comparison_point: Option<&str>,
    protected_paths: &[String],
) -> Result<CheckedStep, CopyError> {
    let commit = copy.save_checkpoint(checkpoint)?;
    let protected_files = match comparison_point {
        Some(comparison_point) => {
            copy.files_changed_between(comparison_point, &commit, protected_paths)?
        }
        None => Vec::new(),
    };
    Ok(CheckedStep {
        commit,
        protected_files,
    })
}
