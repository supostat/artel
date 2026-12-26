use crate::changes_of_the_copy::ChangesOfTheCopy;

pub struct SessionBriefing {
    pub another_session_worked_on_the_task: bool,
    pub branch_older_than_the_task: Option<String>,
    pub summaries_of_passed_steps: Vec<(String, Option<String>)>,
    pub changes_of_the_copy: Option<ChangesOfTheCopy>,
}

impl SessionBriefing {
    pub fn text(&self) -> Option<String> {
        let paragraphs: Vec<String> = [
            self.branch_before_the_task(),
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
        Some(format!(
            "The task started on branch `{branch}`, which existed before the task and may \
             already hold work."
        ))
    }

    fn passed_steps(&self) -> Option<String> {
        if self.summaries_of_passed_steps.is_empty() {
            return None;
        }
        let mut text = "Steps passed so far:".to_owned();
        for (step, summary) in &self.summaries_of_passed_steps {
            match summary {
                Some(summary) => text.push_str(&format!("\n- `{step}`: {}", summary.trim())),
                None => text.push_str(&format!("\n- `{step}`")),
            }
        }
        Some(text)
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
