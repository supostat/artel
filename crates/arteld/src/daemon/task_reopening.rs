use artel_core::task::{Continuation, NewTask};
use artel_proto::{EventKind, ResponseError, TaskAddress, TaskOutcome, TaskReopen};

use super::{Answer, Daemon};
use crate::continued_work::ContinuedWork;
use crate::daemon_error::DaemonError;
use crate::earlier_task::EarlierTask;
use crate::step_summary::StepSummary;

impl Daemon {
    pub(super) fn reopen_task(&mut self, task_reopen: TaskReopen) -> Result<Answer, ResponseError> {
        let TaskReopen {
            project,
            task,
            workflow,
        } = task_reopen;
        let task = TaskAddress { project, task };
        let branch = self.branch_to_go_on_with(&task)?;
        let run = self.run(&task)?;
        let project_settings = self.project_settings(&task.project)?;
        let template = self.workflow_template(
            &task.project,
            workflow
                .as_deref()
                .unwrap_or_else(|| run.history.workflow()),
            &project_settings,
        )?;
        self.refuse_the_branch_of_an_open_task(&task.project, &branch)?;
        self.refuse_a_copy_that_cannot_be_replaced(&task, &branch)?;
        let new_task = NewTask {
            number: self.next_number_in(&task.project),
            title: run.state.title().to_owned(),
            existing_branch: Some(branch),
            continuation: Some(Continuation {
                task: task.task,
                remarks: run.state.remarks().to_vec(),
            }),
        };
        self.begin_task(task.project, new_task, &template, &project_settings)
    }

    fn branch_to_go_on_with(&self, task: &TaskAddress) -> Result<String, DaemonError> {
        let run = self.run(task)?;
        let task = task.clone();
        let Some(outcome) = run.state.outcome() else {
            return Err(DaemonError::ReopeningOfOpenTask { task });
        };
        self.refuse_a_continued_task(&task)?;
        if run.teardown_is_not_over() {
            return Err(DaemonError::TaskIsBusy { task });
        }
        let Some(branch) = run.history.branch() else {
            return Err(DaemonError::TaskWithoutBranch { task });
        };
        if outcome == TaskOutcome::Abandoned {
            return Err(DaemonError::ReopeningOfAbandonedTask { task });
        }
        if run.state.remarks().is_empty() {
            return Err(DaemonError::NoRemarksToWorkOn { task });
        }
        Ok(branch.to_owned())
    }

    fn refuse_a_copy_that_cannot_be_replaced(
        &self,
        task: &TaskAddress,
        branch: &str,
    ) -> Result<(), DaemonError> {
        let copies = self.copies_of(&task.project)?;
        let copy_to_be_replaced = copies.of_task(task.task)?;
        copies.refuse_a_branch_unfit_for_a_copy(branch, copy_to_be_replaced.as_ref())?;
        match copy_to_be_replaced {
            Some(copy) if copy.has_uncommitted_changes()? => {
                Err(DaemonError::UncommittedChangesNotCarriedOver { task: task.clone() })
            }
            _ => Ok(()),
        }
    }

    pub(super) fn refuse_a_continued_task(&self, task: &TaskAddress) -> Result<(), DaemonError> {
        match self.task_that_continues(task) {
            Some(next_task) => Err(DaemonError::TaskAlreadyContinued {
                task: task.clone(),
                next_task,
            }),
            None => Ok(()),
        }
    }

    pub(super) fn task_that_continues(&self, task: &TaskAddress) -> Option<TaskAddress> {
        self.tasks
            .iter()
            .find(|(next_task, run)| {
                next_task.project == task.project && run.history.continues() == Some(task.task)
            })
            .map(|(next_task, _)| next_task.clone())
    }

    fn task_continued_by(&self, task: &TaskAddress) -> Result<Option<TaskAddress>, DaemonError> {
        let continued_task = self.run(task)?.history.continues();
        Ok(continued_task.map(|continued_task| TaskAddress {
            project: task.project.clone(),
            task: continued_task,
        }))
    }

    pub(super) fn record_the_removal_of_the_copy_replaced_by(
        &mut self,
        task: &TaskAddress,
    ) -> Result<(), DaemonError> {
        let Some(earlier_task) = self.task_continued_by(task)? else {
            return Ok(());
        };
        let Some(copy_in_the_journal) = self.run(&earlier_task)?.history.copy() else {
            return Ok(());
        };
        let copy_removed = self.occurrence_of_task(
            &earlier_task,
            EventKind::CopyRemoved {
                directory: copy_in_the_journal.directory.clone(),
            },
        )?;
        self.record(&earlier_task.project, copy_removed, None)?;
        Ok(())
    }

    pub(super) fn work_continued_by(
        &self,
        task: &TaskAddress,
    ) -> Result<Option<ContinuedWork>, DaemonError> {
        let Some(continued_task) = self.task_continued_by(task)? else {
            return Ok(None);
        };
        Ok(Some(ContinuedWork {
            task: continued_task.task,
            remarks: self.run(task)?.history.remarks_to_work_on().to_vec(),
            earlier_tasks: self.earlier_tasks_up_to(continued_task)?,
        }))
    }

    fn earlier_tasks_up_to(&self, last_task: TaskAddress) -> Result<Vec<EarlierTask>, DaemonError> {
        let mut from_late_to_early = Vec::new();
        let mut next_to_visit = Some(last_task);
        while let Some(task) = next_to_visit {
            from_late_to_early.push(EarlierTask {
                number: task.task,
                summaries_of_passed_steps: self.summaries_of_passed_steps(&task)?,
            });
            next_to_visit = self.task_continued_by(&task)?;
        }
        from_late_to_early.reverse();
        Ok(from_late_to_early)
    }

    pub(super) fn summaries_of_passed_steps(
        &self,
        task: &TaskAddress,
    ) -> Result<Vec<StepSummary>, DaemonError> {
        self.run(task)?
            .history
            .passed_steps()
            .iter()
            .map(|passed_step| {
                Ok(StepSummary {
                    step: passed_step.step.clone(),
                    summary: self.text_of_body(task, passed_step.summary.clone())?,
                })
            })
            .collect()
    }
}
