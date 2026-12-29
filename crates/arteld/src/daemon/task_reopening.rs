use artel_core::task::{Continuation, NewTask};
use artel_proto::{ContinuedTask, ResponseError, TaskAddress, TaskOutcome, TaskReopen};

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
            discard_changes,
        } = task_reopen;
        let task = TaskAddress { project, task };
        self.journal(&task.project)?;
        self.refuse_new_work_in(&task.project)?;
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
        let copy_to_replace = self.copy_with_the_work_of(&task)?;
        self.refuse_a_copy_that_cannot_be_replaced(
            &task,
            copy_to_replace.as_ref(),
            &branch,
            discard_changes,
        )?;
        let continues = ContinuedTask {
            task: task.task,
            copy_of_task: copy_to_replace
                .as_ref()
                .map(|copy| copy.task())
                .filter(|task_with_the_copy| *task_with_the_copy != task.task),
            saved_work: self.save_the_work_of(&task, copy_to_replace, &branch, discard_changes)?,
            accepted_work: (run.state.outcome() == Some(TaskOutcome::Abandoned))
                .then(|| run.state.accepted_work()),
        };
        let new_task = NewTask {
            number: self.next_number_in(&task.project),
            title: run.state.title().to_owned(),
            existing_branch: Some(branch),
            continuation: Some(Continuation {
                continues,
                remarks: run.remarks_not_worked_off(),
            }),
        };
        self.begin_task(task.project, new_task, &template, &project_settings)
    }

    fn branch_to_go_on_with(&self, task: &TaskAddress) -> Result<String, DaemonError> {
        let run = self.run(task)?;
        let task = task.clone();
        if run.state.outcome().is_none() {
            return Err(DaemonError::ReopeningOfOpenTask { task });
        }
        self.refuse_a_continued_task(&task)?;
        self.refuse_a_copy_that_is_being_removed(&TaskAddress {
            project: task.project.clone(),
            task: run
                .history
                .takeover_not_finished()
                .map_or(task.task, ContinuedTask::task_with_the_copy),
        })?;
        if run.teardown_is_not_over() {
            return Err(DaemonError::TaskIsBusy { task });
        }
        let Some(branch) = run.history.branch() else {
            return Err(DaemonError::TaskWithoutBranch { task });
        };
        if run.remarks_not_worked_off().is_empty() {
            return Err(DaemonError::NoRemarksToWorkOn { task });
        }
        Ok(branch.to_owned())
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
                next_task.project == task.project
                    && run
                        .history
                        .continues()
                        .is_some_and(|continued_task| continued_task.task == task.task)
            })
            .map(|(next_task, _)| next_task.clone())
    }

    fn task_continued_by(&self, task: &TaskAddress) -> Result<Option<TaskAddress>, DaemonError> {
        let continued_task = self.run(task)?.history.continues();
        Ok(continued_task.map(|continued_task| TaskAddress {
            project: task.project.clone(),
            task: continued_task.task,
        }))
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
        let journal = self.journal(&task.project)?;
        self.run(task)?
            .history
            .passed_steps()
            .map(|passed_step| {
                let summary = passed_step
                    .summary
                    .as_ref()
                    .map(|summary| journal.read_body(summary))
                    .transpose()?;
                Ok(StepSummary {
                    step: passed_step.step.clone(),
                    summary: summary.map(|text| String::from_utf8_lossy(&text).into_owned()),
                })
            })
            .collect()
    }
}
