use artel_proto::BodyReference;

use super::words_of_the_human::words_of_the_human;
use super::{
    BranchObstacle, FailedCommand, FailedSync, MisplacedCopy, QuestionAnswer, ReadyBranchPurpose,
    Remark, Rework, SkippedStep, TestCountFinding, TestCountProblem, UnreadyBranch, last_lines,
    remark_list,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HarnessNote {
    Instruction {
        task_title: String,
        instruction: String,
    },
    RedQuickCheck {
        red_commands: Vec<FailedCommand>,
    },
    GateFailure {
        attempt: u64,
        failed_command: Option<FailedCommand>,
    },
    BranchNotReady {
        obstacle: BranchObstacle,
    },
    ProtectedFilesRejected {
        files: Vec<String>,
    },
    TestCountRejected {
        finding: TestCountFinding,
    },
    Rework {
        step: String,
        rework: Rework,
    },
    StepsSkipped {
        steps: Vec<SkippedStep>,
    },
    ReturnedByTheHuman {
        from: String,
        to: String,
        remarks: Vec<Remark>,
    },
    Interruption {
        task_title: String,
        instruction: String,
    },
    WordsOfTheInterruptedTurn {
        answers: Vec<QuestionAnswer>,
        messages: Vec<BodyReference>,
    },
    Reminder,
    ReadySignalDropped,
}

impl HarnessNote {
    pub(super) fn text<ReadError>(
        &self,
        read_body: impl Fn(&BodyReference) -> Result<Vec<u8>, ReadError>,
        output_tail_lines: u32,
    ) -> Result<String, ReadError> {
        Ok(match self {
            Self::Instruction {
                task_title,
                instruction,
            } => step_brief(task_title, instruction),
            Self::RedQuickCheck { red_commands } => {
                red_quick_check_text(red_commands, read_body, output_tail_lines)?
            }
            Self::GateFailure {
                attempt,
                failed_command,
            } => {
                let output = failed_command
                    .as_ref()
                    .and_then(|failed_command| failed_command.output.as_ref())
                    .map(read_body)
                    .transpose()?;
                gate_failure_text(
                    *attempt,
                    failed_command.as_ref(),
                    output.as_deref(),
                    output_tail_lines,
                )
            }
            Self::BranchNotReady {
                obstacle: BranchObstacle::NotReady(unready_branch),
            } => branch_not_ready_text(unready_branch),
            Self::BranchNotReady {
                obstacle: BranchObstacle::NotSynchronized(failed_sync),
            } => branch_not_synchronized_text(failed_sync, read_body, output_tail_lines)?,
            Self::ProtectedFilesRejected { files } => protected_files_text(files),
            Self::TestCountRejected { finding } => {
                test_count_text(finding, read_body, output_tail_lines)?
            }
            Self::Rework { step, rework } => rework_text(step, rework),
            Self::StepsSkipped { steps } => skipped_steps_text(steps),
            Self::ReturnedByTheHuman { from, to, remarks } => {
                return_by_the_human_text(from, to, remarks)
            }
            Self::Interruption {
                task_title,
                instruction,
            } => format!(
                "The previous turn was interrupted before it finished. Continue the step.\n\n{}",
                step_brief(task_title, instruction)
            ),
            Self::WordsOfTheInterruptedTurn { answers, messages } => format!(
                "The interrupted turn began with these words of the human. \
                 Act on what is not done yet.\n\n{}",
                words_of_the_human(answers, messages, read_body)?.join("\n\n")
            ),
            Self::ReadySignalDropped => "The step was signalled ready, but a message of the human \
                                         waited to be read, so the signal is dropped. Act on the \
                                         message; after that the step has to be signalled ready \
                                         again."
                .to_owned(),
            Self::Reminder => "The turn ended without a ready signal. If the step is done, call \
                               `step_done`. If you cannot go on, call `blocked` with the reason. \
                               Otherwise continue the step."
                .to_owned(),
        })
    }
}

fn step_brief(task_title: &str, instruction: &str) -> String {
    format!("Task: {task_title}\n\n{instruction}")
}

fn red_quick_check_text<ReadError>(
    red_commands: &[FailedCommand],
    read_body: impl Fn(&BodyReference) -> Result<Vec<u8>, ReadError>,
    output_tail_lines: u32,
) -> Result<String, ReadError> {
    let mut text = "The quick check after the previous turn failed.".to_owned();
    for red_command in red_commands {
        text.push_str(&format!("\n\n{}.", red_command.failure()));
        if let Some(output) = &red_command.output {
            text.push_str(&end_of_the_output(&read_body(output)?, output_tail_lines));
        }
    }
    text.push_str("\n\nFix the cause as you go on with the step.");
    Ok(text)
}

fn end_of_the_output(output: &[u8], output_tail_lines: u32) -> String {
    format!(
        "\n\nThe end of its output:\n{}",
        last_lines(&String::from_utf8_lossy(output), output_tail_lines)
    )
}

fn gate_failure_text(
    attempt: u64,
    failed_command: Option<&FailedCommand>,
    output: Option<&[u8]>,
    output_tail_lines: u32,
) -> String {
    let mut text = match failed_command {
        Some(failed_command) => format!(
            "Gate attempt {attempt} failed: {}.",
            failed_command.failure()
        ),
        None => format!("Gate attempt {attempt} failed."),
    };
    if let Some(output) = output {
        text.push_str(&end_of_the_output(output, output_tail_lines));
    }
    text.push_str("\n\nFix the cause and signal again that the step is ready.");
    text
}

fn branch_not_ready_text(unready_branch: &UnreadyBranch) -> String {
    let branch_of_the_task = &unready_branch.branch_of_the_task;
    let mut text = match unready_branch.purpose {
        ReadyBranchPurpose::EndOfTheTask => format!(
            "The task ends when all its work is committed on branch `{branch_of_the_task}`. \
             This is not so yet."
        ),
        ReadyBranchPurpose::SyncWithTheMainBranch => format!(
            "Before the human looks at the step, branch `{branch_of_the_task}` has to be brought \
             up to date with the main branch. For this all its work has to be committed on it. \
             This is not so yet."
        ),
    };
    if let Some(operation) = &unready_branch.unfinished_operation {
        text.push_str(&format!(
            "\n\n`git {operation}` is not finished in the working copy. Finish it or abort it."
        ));
    }
    match &unready_branch.misplaced_copy {
        Some(MisplacedCopy::OnAnotherBranch(branch)) => text.push_str(&format!(
            "\n\nThe working copy is on branch `{branch}`. \
             Bring the work to `{branch_of_the_task}` and stay on it."
        )),
        Some(MisplacedCopy::OnNoBranch) => text.push_str(&format!(
            "\n\nThe working copy is on no branch. \
             Bring the work to `{branch_of_the_task}` and stay on it."
        )),
        None => {}
    }
    if !unready_branch.uncommitted.is_empty() {
        text.push_str(&format!(
            "\n\nThese files are not committed:\n- {}\n\n\
             Commit what belongs to the task and remove what does not.",
            unready_branch.uncommitted.join("\n- ")
        ));
    }
    text.push_str("\n\nAfter that signal again that the step is ready.");
    text
}

fn branch_not_synchronized_text<ReadError>(
    failed_sync: &FailedSync,
    read_body: impl Fn(&BodyReference) -> Result<Vec<u8>, ReadError>,
    output_tail_lines: u32,
) -> Result<String, ReadError> {
    let mut text = format!(
        "Branch `{}` is behind the main branch, and the harness could not bring it up to date: \
         {}. The working copy is back as it was before.",
        failed_sync.branch_of_the_task,
        failed_sync.failure()
    );
    if !failed_sync.conflicting_files.is_empty() {
        text.push_str(&format!(
            "\n\nThese files conflict:\n- {}",
            failed_sync.conflicting_files.join("\n- ")
        ));
    }
    if let Some(output) = &failed_sync.output {
        text.push_str(&end_of_the_output(&read_body(output)?, output_tail_lines));
    }
    let what_to_do = if failed_sync.conflicting_files.is_empty() {
        "put right what stops it"
    } else {
        "resolve the conflicts so that both the work of the task and the changes of the main \
         branch stay"
    };
    text.push_str(&format!(
        "\n\nRun `{}` yourself, {what_to_do}, and bring it to its end.\n\n\
         After that signal again that the step is ready.",
        failed_sync.command()
    ));
    Ok(text)
}

fn protected_files_text(files: &[String]) -> String {
    format!(
        "The human did not accept the changes of these protected files:\n- {}\n\n\
         Undo these changes and signal again that the step is ready.",
        files.join("\n- ")
    )
}

fn test_count_text<ReadError>(
    finding: &TestCountFinding,
    read_body: impl Fn(&BodyReference) -> Result<Vec<u8>, ReadError>,
    output_tail_lines: u32,
) -> Result<String, ReadError> {
    let mut text = format!(
        "The human did not accept the number of tests. {}.",
        finding.description()
    );
    let what_to_do = match &finding.problem {
        TestCountProblem::Fewer { .. } if finding.follows_an_uncounted_sync => {
            "Bring the removed tests back, except those that the main branch removed itself,"
        }
        TestCountProblem::Fewer { .. } => "Bring the removed tests back",
        TestCountProblem::Unknown(failed_count) => {
            if let Some(output) = &failed_count.output {
                text.push_str(&end_of_the_output(&read_body(output)?, output_tail_lines));
            }
            "Make the tests countable again"
        }
    };
    text.push_str(&format!(
        "\n\n{what_to_do} and signal again that the step is ready."
    ));
    Ok(text)
}

fn rework_text(step: &str, rework: &Rework) -> String {
    let mut text = if rework.rejected_step == step {
        format!("The human rejected step `{step}`.")
    } else {
        format!(
            "The human rejected step `{}`, the task is back on step `{step}`.",
            rework.rejected_step
        )
    };
    push_the_remarks(&mut text, &rework.remarks);
    text
}

fn return_by_the_human_text(from: &str, to: &str, remarks: &[Remark]) -> String {
    let mut text = if from == to {
        format!("The human told the harness to start step `{to}` over.")
    } else {
        format!("The human returned the task from step `{from}` to step `{to}`.")
    };
    push_the_remarks(&mut text, remarks);
    text
}

fn push_the_remarks(text: &mut String, remarks: &[Remark]) {
    if !remarks.is_empty() {
        text.push_str(&format!("\n\n{}", remark_list(remarks)));
    }
}

fn skipped_steps_text(steps: &[SkippedStep]) -> String {
    let skips: Vec<String> = steps
        .chunk_by(|earlier, later| {
            earlier.unmet_condition.is_none() && later.unmet_condition.is_none()
        })
        .map(text_of_steps_skipped_together)
        .collect();
    skips.join("\n\n")
}

fn text_of_steps_skipped_together(steps: &[SkippedStep]) -> String {
    match steps {
        [
            SkippedStep {
                step,
                unmet_condition: Some(command),
            },
        ] => {
            format!("The harness skipped step `{step}`: its condition `{command}` was not met.")
        }
        [SkippedStep { step, .. }] => format!(
            "The human skipped step `{step}`. Its work may be unfinished, and nothing checked it."
        ),
        steps => {
            let names: Vec<&str> = steps.iter().map(|skipped| skipped.step.as_str()).collect();
            format!(
                "The human skipped these steps: `{}`. \
                 Their work may be unfinished, and nothing checked it.",
                names.join("`, `")
            )
        }
    }
}
