use artel_proto::{BranchLag, RestorePoint, TaskStep};

use super::{DecisionHandling, DecisionOption};
use crate::settings::DecisionMode;
use crate::task::{
    BranchObstacle, FailedCommand, FailedSync, MisplacedCopy, ReadyBranchPurpose,
    StackCommandsFailure, TestCountFinding, UnreadyBranch,
};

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

    pub(crate) fn step_approval(
        step: &TaskStep,
        protected_files: &[String],
        test_count_finding: Option<&TestCountFinding>,
    ) -> Self {
        let rationale = if step.gate.is_empty() {
            "The step has no gate: it got here by the ready signal."
        } else {
            "The gate of the step passed."
        };
        Self {
            question: format!(
                "{}Approve step `{}`?",
                findings_of_the_check(protected_files, test_count_finding),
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

    pub(crate) fn base_gate_red(
        red_commands: &[FailedCommand],
        failed_count: Option<&FailedCommand>,
    ) -> Self {
        let mut findings = Vec::new();
        if !red_commands.is_empty() {
            let failures: Vec<String> = red_commands.iter().map(FailedCommand::failure).collect();
            findings.push(format!(
                "The gate is red before the work starts: {}.",
                failures.join("; ")
            ));
        }
        if let Some(failed_count) = failed_count {
            findings.push(format!(
                "The number of tests is unknown: {}.",
                failed_count.failure()
            ));
        }
        Self {
            question: format!(
                "{} Start the work anyway, check again or abandon the task?",
                findings.join(" ")
            ),
            options: vec![
                DecisionOption::new(DecisionOption::CONTINUE, "Start the work anyway"),
                DecisionOption::new(DecisionOption::RETRY, "Check again"),
                DecisionOption::new(DecisionOption::ABANDON, "Abandon the task"),
            ],
            recommended: None,
            rationale: Some(
                "No agent has touched the working copy yet, so the cause is not its work."
                    .to_owned(),
            ),
        }
    }

    pub(crate) fn condition_unknown(
        step: &TaskStep,
        broken_command: Option<&FailedCommand>,
    ) -> Self {
        let cause = broken_command.map_or_else(
            || "the human stopped the check".to_owned(),
            FailedCommand::failure,
        );
        Self {
            question: format!(
                "It is unknown whether the condition of step `{}` is met: {cause}. \
                 Run the step, check again or abandon the task? \
                 To skip the step, use `artel task skip`.",
                step.id
            ),
            options: vec![
                DecisionOption::new(DecisionOption::CONTINUE, "Run the step"),
                DecisionOption::new(DecisionOption::RETRY, "Check the condition again"),
                DecisionOption::new(DecisionOption::ABANDON, "Abandon the task"),
            ],
            recommended: None,
            rationale: broken_command.map(|_| {
                "Exit code 0 means that the condition is met, 1 that it is not. \
                 Nothing else is an answer."
                    .to_owned()
            }),
        }
    }

    pub(crate) fn stack_snapshot_failed(step: &TaskStep, failure: &StackCommandsFailure) -> Self {
        Self {
            question: format!(
                "The state of the stack was not saved at the start of step `{}`: {}. \
                 Save it again, run the step without it or abandon the task?",
                step.id,
                failure.cause()
            ),
            options: vec![
                DecisionOption::new(
                    DecisionOption::CONTINUE,
                    "Run the step without a saved state",
                ),
                DecisionOption::new(DecisionOption::RETRY, "Save the state again"),
                DecisionOption::new(DecisionOption::ABANDON, "Abandon the task"),
            ],
            recommended: None,
            rationale: Some(
                "Without it a restore to a turn of this step returns only the files.".to_owned(),
            ),
        }
    }

    pub(crate) fn stack_not_saved_before_a_restore(
        to: RestorePoint,
        failure: &StackCommandsFailure,
    ) -> Self {
        Self {
            question: format!(
                "The restore to {} is held, nothing has changed yet: \
                 the stack as it is now was not saved: {}. \
                 If you go on without it, nothing will bring the present stack back. \
                 Save it again, go on without it or cancel the restore?",
                name_of(to),
                failure.cause()
            ),
            options: vec![
                DecisionOption::new(DecisionOption::RETRY, "Save the stack again and go on"),
                DecisionOption::new(DecisionOption::CONTINUE, "Go on without saving the stack"),
                DecisionOption::new(DecisionOption::CANCEL, "Cancel the restore"),
            ],
            recommended: None,
            rationale: None,
        }
    }

    pub(crate) fn files_not_returned(to: RestorePoint, previous_files: Option<&str>) -> Self {
        let whereabouts_of_the_files = match previous_files {
            Some(reference) => format!("The files as they were are kept in `{reference}`."),
            None => "The files were not touched.".to_owned(),
        };
        Self {
            question: format!(
                "The restore to {} is held: git could not return the files. \
                 {whereabouts_of_the_files} Try again or cancel the restore?",
                name_of(to)
            ),
            options: vec![
                DecisionOption::new(DecisionOption::RETRY, "Return the files again"),
                DecisionOption::new(DecisionOption::CANCEL, "Cancel the restore"),
            ],
            recommended: None,
            rationale: Some("The stack has not been touched.".to_owned()),
        }
    }

    pub(crate) fn stack_not_returned(to: RestorePoint, failure: &StackCommandsFailure) -> Self {
        Self {
            question: format!(
                "The files are back at {}, but the stack is not: {}. \
                 Return the stack again, leave it as it is or abandon the task?",
                name_of(to),
                failure.cause()
            ),
            options: vec![
                DecisionOption::new(DecisionOption::RETRY, "Return the stack again"),
                DecisionOption::new(DecisionOption::CONTINUE, "Leave the stack as it is"),
                DecisionOption::new(DecisionOption::ABANDON, "Abandon the task"),
            ],
            recommended: None,
            rationale: Some(
                "The commands may have changed a part of the stack. \
                 `artel task restore` to another point is possible too."
                    .to_owned(),
            ),
        }
    }

    pub(crate) fn gate_protection(
        step: &TaskStep,
        protected_files: &[String],
        test_count_finding: Option<&TestCountFinding>,
    ) -> Self {
        Self {
            question: format!(
                "{}Accept this and pass step `{}`?",
                findings_of_the_check(protected_files, test_count_finding),
                step.id
            ),
            options: vec![
                DecisionOption::new(DecisionOption::ACCEPT, "Accept this, the step passes"),
                DecisionOption::new(
                    DecisionOption::REJECT,
                    "Reject this, the agent has to put it right",
                ),
                DecisionOption::new(DecisionOption::ABANDON, "Abandon the task"),
            ],
            recommended: None,
            rationale: Some("The step has no `approve`, so nobody else looks at this.".to_owned()),
        }
    }

    pub(crate) fn protected_files_before_a_skip(
        step: &TaskStep,
        protected_files: &[String],
    ) -> Self {
        Self::finding_before_a_skip(step, &findings_of_the_check(protected_files, None))
    }

    pub(crate) fn branch_not_ready_before_a_skip(
        step: &TaskStep,
        obstacle: &BranchObstacle,
    ) -> Self {
        Self::finding_before_a_skip(step, &findings_about_the_obstacle(obstacle))
    }

    fn finding_before_a_skip(step: &TaskStep, findings: &str) -> Self {
        Self {
            question: format!("{findings}Accept this and skip step `{}`?", step.id),
            options: vec![
                DecisionOption::new(DecisionOption::ACCEPT, "Accept this, the step is skipped"),
                DecisionOption::new(
                    DecisionOption::REJECT,
                    "Reject this, the step goes on and the agent has to put it right",
                ),
                DecisionOption::new(DecisionOption::ABANDON, "Abandon the task"),
            ],
            recommended: None,
            rationale: Some(
                "This is the last step, so nothing looks at this after the skip.".to_owned(),
            ),
        }
    }

    pub(crate) fn branch_not_ready(
        step: &TaskStep,
        obstacle: &BranchObstacle,
        used_up_returns: Option<u64>,
    ) -> Self {
        let rationale = match used_up_returns {
            Some(returns) => {
                format!("The agent was sent back {returns} times in a row and it did not help.")
            }
            None => "The step is a dialog, so the harness does not send the agent back by itself."
                .to_owned(),
        };
        Self {
            question: format!(
                "{}Accept this and go on with step `{}`?",
                findings_about_the_obstacle(obstacle),
                step.id
            ),
            options: vec![
                DecisionOption::new(DecisionOption::ACCEPT, "Accept this, the step goes on"),
                DecisionOption::new(
                    DecisionOption::REJECT,
                    "Reject this, the agent has to put it right",
                ),
                DecisionOption::new(DecisionOption::ABANDON, "Abandon the task"),
            ],
            recommended: None,
            rationale: Some(rationale),
        }
    }

    pub(crate) fn branch_behind(
        step: &TaskStep,
        branch_of_the_task: &str,
        lag: &BranchLag,
    ) -> Self {
        Self {
            question: format!(
                "Branch `{branch_of_the_task}` is {}. \
                 Bring it up to date before step `{}` goes on?",
                behind_the_main_branch(lag),
                step.id
            ),
            options: vec![
                DecisionOption::new(
                    DecisionOption::REBASE,
                    "Rebase the branch onto the main branch",
                ),
                DecisionOption::new(DecisionOption::MERGE, "Merge the main branch into it"),
                DecisionOption::new(
                    DecisionOption::CONTINUE,
                    "Go on without it until the main branch moves again",
                ),
                DecisionOption::new(DecisionOption::ABANDON, "Abandon the task"),
            ],
            recommended: None,
            rationale: Some(
                "The project says `sync = \"ask\"`, so the harness does not choose by itself."
                    .to_owned(),
            ),
        }
    }

    pub(crate) fn attempt_ceiling(
        step: &str,
        last_attempt: u64,
        more_attempts: u64,
        failure: Option<String>,
    ) -> Self {
        Self {
            question: format!(
                "The gate of step `{step}` failed on attempt {last_attempt}, the last one allowed. \
                 Give the step more attempts or abandon the task?"
            ),
            options: vec![
                DecisionOption::new(
                    DecisionOption::CONTINUE,
                    format!("Allow more attempts: {more_attempts}"),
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

fn name_of(restore_point: RestorePoint) -> String {
    match restore_point {
        RestorePoint::BeforeTurn(turn) => format!("the point before turn {turn}"),
        RestorePoint::BeforeRestore(restore) => format!("the point before restore {restore}"),
    }
}

fn findings_about_the_obstacle(obstacle: &BranchObstacle) -> String {
    match obstacle {
        BranchObstacle::NotReady(unready_branch) => findings_about_the_branch(unready_branch),
        BranchObstacle::NotSynchronized(failed_sync) => findings_of_the_sync(failed_sync),
    }
}

fn findings_about_the_branch(unready_branch: &UnreadyBranch) -> String {
    let branch_of_the_task = &unready_branch.branch_of_the_task;
    let mut findings = match unready_branch.purpose {
        ReadyBranchPurpose::EndOfTheTask => String::new(),
        ReadyBranchPurpose::SyncWithTheMainBranch => format!(
            "Branch `{branch_of_the_task}` cannot be brought up to date with the main branch yet. "
        ),
    };
    if let Some(operation) = &unready_branch.unfinished_operation {
        findings.push_str(&format!(
            "`git {operation}` is not finished in the working copy. "
        ));
    }
    match &unready_branch.misplaced_copy {
        Some(MisplacedCopy::OnAnotherBranch(branch)) => findings.push_str(&format!(
            "The working copy is on branch `{branch}`, not on `{branch_of_the_task}`. "
        )),
        Some(MisplacedCopy::OnNoBranch) => findings.push_str(&format!(
            "The working copy is on no branch, not on `{branch_of_the_task}`. "
        )),
        None => {}
    }
    if !unready_branch.uncommitted.is_empty() {
        findings.push_str(&format!(
            "Files not committed: {}. ",
            unready_branch.uncommitted.join(", ")
        ));
    }
    if let Some(lag) = &unready_branch.lag_to_catch_up {
        findings.push_str(&format!(
            "The branch is {} and stays so if you accept this. ",
            behind_the_main_branch(lag)
        ));
    }
    findings
}

fn behind_the_main_branch(lag: &BranchLag) -> String {
    match lag.commits_behind {
        1 => "1 commit behind the main branch".to_owned(),
        commits_behind => format!("{commits_behind} commits behind the main branch"),
    }
}

fn findings_of_the_sync(failed_sync: &FailedSync) -> String {
    let mut findings = format!(
        "Branch `{}` is behind the main branch and could not be brought up to date: {}. ",
        failed_sync.branch_of_the_task,
        failed_sync.failure()
    );
    if !failed_sync.conflicting_files.is_empty() {
        findings.push_str(&format!(
            "Files in conflict: {}. ",
            failed_sync.conflicting_files.join(", ")
        ));
    }
    findings
}

fn findings_of_the_check(
    protected_files: &[String],
    test_count_finding: Option<&TestCountFinding>,
) -> String {
    let mut findings = String::new();
    if !protected_files.is_empty() {
        findings.push_str(&format!(
            "Protected files changed: {}. ",
            protected_files.join(", ")
        ));
    }
    if let Some(finding) = test_count_finding {
        findings.push_str(&format!("{}. ", finding.description()));
    }
    findings
}
