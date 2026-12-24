use artel_proto::BodyReference;

use super::{FailedGateCommand, Remark, Rework};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HarnessNote {
    Instruction {
        task_title: String,
        instruction: String,
    },
    GateFailure {
        attempt: u64,
        failed_command: Option<FailedGateCommand>,
    },
    Rework {
        task_title: String,
        step: String,
        instruction: String,
        rework: Rework,
    },
    Interruption {
        task_title: String,
        instruction: String,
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
            Self::Rework {
                task_title,
                step,
                instruction,
                rework,
            } => format!(
                "{}\n\n{}",
                rework_text(step, rework),
                step_brief(task_title, instruction)
            ),
            Self::Interruption {
                task_title,
                instruction,
            } => format!(
                "The previous turn was interrupted before it finished. Continue the step.\n\n{}",
                step_brief(task_title, instruction)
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

fn gate_failure_text(
    attempt: u64,
    failed_command: Option<&FailedGateCommand>,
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
        text.push_str("\n\nThe end of its output:\n");
        text.push_str(&last_lines(
            &String::from_utf8_lossy(output),
            output_tail_lines,
        ));
    }
    text.push_str("\n\nFix the cause and signal again that the step is ready.");
    text
}

fn last_lines(text: &str, line_count: u32) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let kept_line_count = usize::try_from(line_count).unwrap_or(usize::MAX);
    lines[lines.len().saturating_sub(kept_line_count)..].join("\n")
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
    if !rework.remarks.is_empty() {
        text.push_str("\n\nRemarks:");
        for (remark, ordinal) in rework.remarks.iter().zip(1..) {
            let ordinal: usize = ordinal;
            text.push_str(&format!("\n{ordinal}. {}", remark_text(remark)));
        }
    }
    text
}

fn remark_text(remark: &Remark) -> String {
    match &remark.place {
        Some(place) => match place.line {
            Some(line) => format!("{}:{line}: {}", place.file, remark.text),
            None => format!("{}: {}", place.file, remark.text),
        },
        None => remark.text.clone(),
    }
}
