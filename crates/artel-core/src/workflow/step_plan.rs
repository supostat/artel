use std::path::Path;

use artel_proto::{Approval, StepMode, StepProgress, TaskAddress, TaskStep};
use toml_edit::Value;

use super::instruction_source::InstructionSource;
use super::step_source::StepSource;
use crate::settings::{ProjectSettings, SettingsError, TableReader, time_limit_text};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepPlan {
    pub revision: u64,
    pub steps: Vec<TaskStep>,
}

impl StepPlan {
    pub fn read(
        text: &str,
        file: &Path,
        steps_of_the_task: &[TaskStep],
        project_settings: &ProjectSettings,
    ) -> Result<Self, SettingsError> {
        let mut document = TableReader::of_text(file, text, None)?;
        let revision = match document.take_required("revision")?.into_value() {
            toml::Value::Integer(revision) => u64::try_from(revision).ok(),
            _ => None,
        }
        .ok_or_else(|| document.invalid("revision", "the number printed with the plan"))?;
        let source = StepSource {
            directory: file.parent().unwrap_or(Path::new("")),
            instructions: InstructionSource::FilesOfTheHuman,
            roles: project_settings.roles(),
            steps_of_the_task: Some(steps_of_the_task),
        };
        let steps = source
            .steps_in(document)?
            .iter()
            .map(|step| step.task_step(project_settings.quick_check()))
            .collect();
        Ok(Self { revision, steps })
    }

    pub fn text(
        &self,
        task: &TaskAddress,
        progress_of: impl Fn(&TaskStep) -> StepProgress,
    ) -> String {
        let steps: String = self
            .steps
            .iter()
            .map(|step| {
                format!(
                    "\n# {}\n[[step]]\n{}",
                    progress_text(progress_of(step)),
                    fields_text(step)
                )
            })
            .collect();
        format!(
            "\
# Steps of task {task}. Change them here and pass the file back:
#   artel task steps {task} --from <file>
# Steps that wait can be changed, added, moved and removed. The current step can
# change its gate, quick, max_attempts and timeout, the steps before it nothing.
revision = {}
{steps}",
            self.revision
        )
    }
}

fn progress_text(progress: StepProgress) -> &'static str {
    match progress {
        StepProgress::Waiting => "waiting",
        StepProgress::Current => "current",
        StepProgress::Passed => "passed",
        StepProgress::Skipped => "skipped",
    }
}

fn fields_text(step: &TaskStep) -> String {
    let mode = match step.mode {
        StepMode::Auto => "auto",
        StepMode::Dialog => "dialog",
    };
    let approval = step.approval.map(|approval| match approval {
        Approval::ByDecisionMode => Value::from(true),
        Approval::Always => Value::from("always"),
    });
    let return_to_an_earlier_step =
        (step.return_step != step.id).then(|| Value::from(step.return_step.as_str()));
    [
        ("id", Some(Value::from(step.id.as_str()))),
        ("role", Some(Value::from(step.role.as_str()))),
        ("mode", Some(Value::from(mode))),
        ("when", (!step.when.is_empty()).then(|| list_of(&step.when))),
        ("gate", Some(list_of(&step.gate))),
        ("quick", Some(list_of(&step.quick))),
        ("approve", approval),
        ("on_fail", return_to_an_earlier_step),
        (
            "max_returns",
            step.max_returns.map(|count| Value::from(i64::from(count))),
        ),
        (
            "max_attempts",
            Some(Value::from(i64::from(step.max_attempts))),
        ),
        (
            "timeout",
            step.gate_timeout_milliseconds
                .map(|milliseconds| Value::from(time_limit_text(milliseconds))),
        ),
        ("instruction", Some(Value::from(step.instruction.as_str()))),
    ]
    .into_iter()
    .filter_map(|(field, value)| Some(format!("{field} = {}\n", value?)))
    .collect()
}

fn list_of(commands: &[String]) -> Value {
    Value::from_iter(commands.iter().map(String::as_str))
}
