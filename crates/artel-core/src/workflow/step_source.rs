use std::path::Path;

use artel_proto::TaskStep;

use super::Step;
use super::instruction_source::InstructionSource;
use crate::settings::{FieldPlace, Roles, SettingsError, TableReader};

#[derive(Debug, Clone, Copy)]
pub(super) struct StepSource<'source> {
    pub(super) directory: &'source Path,
    pub(super) instructions: InstructionSource<'source>,
    pub(super) roles: &'source Roles,
    pub(super) steps_of_the_task: Option<&'source [TaskStep]>,
}

impl StepSource<'_> {
    pub(super) fn steps_in(
        &self,
        mut document: TableReader<'_>,
    ) -> Result<Vec<Step>, SettingsError> {
        let step_sections = document
            .take_required("step")?
            .into_section_list(Some(FieldPlace::Step))?;
        if step_sections.is_empty() {
            return Err(document.invalid("step", "at least one step"));
        }
        document.finish()?;
        let mut steps = Vec::new();
        for step_section in step_sections {
            steps.push(Step::read(step_section, self, &steps)?);
        }
        Ok(steps)
    }

    pub(super) fn is_a_plan_of_a_task(&self) -> bool {
        self.steps_of_the_task.is_some()
    }

    pub(super) fn step_of_the_task(&self, id: &str) -> Option<&TaskStep> {
        self.steps_of_the_task?.iter().find(|step| step.id == id)
    }
}
