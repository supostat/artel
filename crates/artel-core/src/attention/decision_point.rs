use artel_proto::TaskStep;

use super::{DecisionHandling, DecisionOption};
use crate::settings::DecisionMode;
use crate::task::FailedCommand;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionPoint {
    pub question: String,
    pub options: Vec<DecisionOption>,
    pub recommended: Option<String>,
    pub rationale: Option<String>,
}

impl DecisionPoint {
    pub fn handling(&self, mode: DecisionMode) -> DecisionHandling {
        match mode {
            DecisionMode::Ask => DecisionHandling::WaitForHuman,
        }
    }

    pub(crate) fn step_approval(step: &TaskStep, protected_files: &[String]) -> Self {
        let rationale = if step.gate.is_empty() {
            "The step has no gate: it got here by the ready signal."
        } else {
            "The gate of the step passed."
        };
        Self {
            question: format!(
                "{}Approve step `{}`?",
                changes_of_protected(protected_files),
                step.id
            ),
            options: vec![
                DecisionOption::new(DecisionOption::APPROVE, "Approve the step"),
                DecisionOption::new(
                    DecisionOption::REJECT,
                    format!("Reject it and return to step `{}`", step.return_step),
                ),
            ],
            recommended: None,
            rationale: Some(rationale.to_owned()),
        }
    }

    pub(crate) fn base_gate_red(red_commands: &[FailedCommand]) -> Self {
        let failures: Vec<String> = red_commands.iter().map(FailedCommand::failure).collect();
        Self {
            question: format!(
                "The gate is red before the work starts: {}. \
                 Start the work anyway, run the gate again or abandon the task?",
                failures.join("; ")
            ),
            options: vec![
                DecisionOption::new(DecisionOption::CONTINUE, "Start the work with the red gate"),
                DecisionOption::new(DecisionOption::RETRY, "Run the gate again"),
                DecisionOption::new(DecisionOption::ABANDON, "Abandon the task"),
            ],
            recommended: None,
            rationale: Some(
                "No agent has touched the working copy yet, so the cause is not its work."
                    .to_owned(),
            ),
        }
    }

    pub(crate) fn gate_protection(step: &TaskStep, protected_files: &[String]) -> Self {
        Self {
            question: format!(
                "{}Accept this and pass step `{}`?",
                changes_of_protected(protected_files),
                step.id
            ),
            options: vec![
                DecisionOption::new(
                    DecisionOption::ACCEPT,
                    "Accept the changes, the step passes",
                ),
                DecisionOption::new(
                    DecisionOption::REJECT,
                    "Reject the changes, the agent has to undo them",
                ),
                DecisionOption::new(DecisionOption::ABANDON, "Abandon the task"),
            ],
            recommended: None,
            rationale: Some(
                "The step has no `approve`, so nobody else looks at these changes.".to_owned(),
            ),
        }
    }

    pub(crate) fn attempt_ceiling(
        step: &TaskStep,
        last_attempt: u64,
        failure: Option<String>,
    ) -> Self {
        Self {
            question: format!(
                "The gate of step `{}` failed on attempt {last_attempt}, the last one allowed. \
                 Give the step more attempts or abandon the task?",
                step.id
            ),
            options: vec![
                DecisionOption::new(
                    DecisionOption::CONTINUE,
                    format!("Allow more attempts: {}", step.max_attempts.max(1)),
                ),
                DecisionOption::new(DecisionOption::ABANDON, "Abandon the task"),
            ],
            recommended: None,
            rationale: Some(match failure {
                Some(failure) => format!("The last attempt failed: {failure}."),
                None => "The last attempt failed.".to_owned(),
            }),
        }
    }

    pub(crate) fn return_ceiling(step: &TaskStep) -> Self {
        let more_returns = step.max_returns.unwrap_or(0).max(1);
        Self {
            question: format!(
                "Step `{}` is rejected again, and its returns to step `{}` are used up. \
                 Allow more returns or abandon the task?",
                step.id, step.return_step
            ),
            options: vec![
                DecisionOption::new(
                    DecisionOption::CONTINUE,
                    format!("Allow more returns: {more_returns}"),
                ),
                DecisionOption::new(DecisionOption::ABANDON, "Abandon the task"),
            ],
            recommended: None,
            rationale: Some(format!(
                "The step allows {} returns for the whole task.",
                step.max_returns.unwrap_or(0)
            )),
        }
    }
}

fn changes_of_protected(files: &[String]) -> String {
    if files.is_empty() {
        String::new()
    } else {
        format!("Protected files changed: {}. ", files.join(", "))
    }
}
