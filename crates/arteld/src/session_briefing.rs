use artel_core::task::remark_list;

use crate::changes_of_the_copy::ChangesOfTheCopy;
use crate::continued_work::ContinuedWork;
use crate::step_summary::StepSummary;

pub struct SessionBriefing {
    pub another_session_worked_on_the_task: bool,
    pub branch_older_than_the_task: Option<String>,
    pub continued_work: Option<ContinuedWork>,
    pub summaries_of_passed_steps: Vec<StepSummary>,
    pub changes_of_the_copy: Option<ChangesOfTheCopy>,
}

impl SessionBriefing {
    pub fn text(&self) -> Option<String> {
        let paragraphs: Vec<String> = [
            self.branch_before_the_task(),
            self.remarks_to_work_on(),
            self.steps_of_the_earlier_tasks(),
            self.passed_steps(),
            self.changes(),
        ]
        .into_iter()
        .flatten()
        .collect();
        if paragraphs.is_empty() {
            return None;
        }
        let opening = self
            .another_session_worked_on_the_task
            .then(|| "You continue a task that another session worked on.".to_owned());
        Some(
            opening
                .into_iter()
                .chain(paragraphs)
                .collect::<Vec<_>>()
                .join("\n\n"),
        )
    }

    fn branch_before_the_task(&self) -> Option<String> {
        let branch = self.branch_older_than_the_task.as_ref()?;
        Some(match &self.continued_work {
            Some(continued_work) => format!(
                "The task continues task {} on branch `{branch}`, which already holds its work. \
                 The human left remarks on that work, this task is to deal with them.",
                continued_work.task
            ),
            None => format!(
                "The task started on branch `{branch}`, which existed before the task and may \
                 already hold work."
            ),
        })
    }

    fn remarks_to_work_on(&self) -> Option<String> {
        let continued_work = self.continued_work.as_ref()?;
        Some(remark_list(&continued_work.remarks))
    }

    fn steps_of_the_earlier_tasks(&self) -> Option<String> {
        let steps: String = self
            .continued_work
            .as_ref()?
            .earlier_tasks
            .iter()
            .flat_map(|earlier_task| {
                earlier_task
                    .summaries_of_passed_steps
                    .iter()
                    .map(|step| format!("\n- task {}, {step}", earlier_task.number))
            })
            .collect();
        (!steps.is_empty()).then(|| format!("Steps passed by the earlier tasks:{steps}"))
    }

    fn passed_steps(&self) -> Option<String> {
        if self.summaries_of_passed_steps.is_empty() {
            return None;
        }
        let steps: String = self
            .summaries_of_passed_steps
            .iter()
            .map(|step| format!("\n- {step}"))
            .collect();
        Some(format!("Steps passed so far:{steps}"))
    }

    fn changes(&self) -> Option<String> {
        let ChangesOfTheCopy { since_commit, diff } = self.changes_of_the_copy.as_ref()?;
        if diff.is_empty() {
            return None;
        }
        Some(if self.branch_older_than_the_task.is_some() {
            format!("Changes of the working copy since commit `{since_commit}`:\n{diff}")
        } else {
            format!("Changes of the working copy since the task started:\n{diff}")
        })
    }
}
