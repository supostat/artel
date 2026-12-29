use artel_core::task::TaskCommand;
use artel_core::workflow::StepPlan;
use artel_proto::{ResponseError, TaskAddress, TaskChangeSteps};
use jiff::Timestamp;

use super::{Answer, Daemon};
use crate::daemon_error::DaemonError;

impl Daemon {
    pub(super) fn print_steps(&self, task: &TaskAddress) -> Result<Answer, ResponseError> {
        let run = self.run(task)?;
        Answer::of(
            run.state
                .step_plan()
                .text(task, |step| run.progress_of(step)),
        )
    }

    pub(super) fn change_steps(
        &mut self,
        task_change_steps: TaskChangeSteps,
    ) -> Result<Answer, ResponseError> {
        let TaskChangeSteps {
            project,
            task,
            file,
            plan,
        } = task_change_steps;
        let task = TaskAddress { project, task };
        if !file.is_absolute() {
            return Err(DaemonError::StepPlanPathNotAbsolute { file }.into());
        }
        let run = self.run(&task)?;
        let project_settings = self.project_settings(&task.project)?;
        let plan = StepPlan::read(&plan, &file, run.state.steps(), &project_settings)
            .map_err(DaemonError::from)?;
        let change = TaskCommand::ChangeSteps(plan.clone());
        run.state
            .decide(
                change.clone(),
                Timestamp::now(),
                self.start_of_work_in(&task.project),
            )
            .map_err(DaemonError::from)?;
        if let Some(step) = run.state.current_step()
            && run.runs_a_check_of_the_step()
            && !plan.steps.contains(step)
        {
            return Err(DaemonError::StepRunsItsCheck {
                step: step.id.clone(),
                task,
            }
            .into());
        }
        self.command_of_the_human(&task, change)
    }
}
