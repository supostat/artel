use std::path::{Component, Path};

use artel_proto::{Approval, StepMode, TaskStep};
use toml::Value;

use super::step_source::StepSource;
use crate::settings::{
    AgentDescription, FieldLocation, LaterStageField, Roles, SettingsError, TableReader,
};

const DEFAULT_ROLE: &str = "implement";
const DEFAULT_MAX_ATTEMPTS: u32 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    id: String,
    instruction: String,
    mode: StepMode,
    role: String,
    when: Vec<String>,
    gate: Vec<String>,
    is_in_the_base_gate: bool,
    quick: Option<Vec<String>>,
    approval: Option<Approval>,
    on_fail: Option<String>,
    max_returns: Option<u32>,
    max_attempts: u32,
    gate_timeout_milliseconds: Option<u64>,
}

impl Step {
    pub(super) fn read(
        mut section: TableReader<'_>,
        source: &StepSource<'_>,
        earlier_steps: &[Step],
    ) -> Result<Self, SettingsError> {
        let id = section.take_required("id")?.into_text()?;
        if id.is_empty() {
            return Err(section.invalid("id", "a non-empty string"));
        }
        if is_among(earlier_steps, &id) {
            return Err(SettingsError::RepeatedStepId {
                location: section.location_of("id"),
                id,
            });
        }
        let step_of_the_task = source.step_of_the_task(&id);
        let declared_instruction = section.take_required("instruction")?.into_text()?;
        let instruction = match step_of_the_task {
            Some(step) if step.instruction == declared_instruction => declared_instruction,
            _ => instruction_text(
                declared_instruction,
                section.location_of("instruction"),
                source,
            )?,
        };
        let mode = match section.take_text("mode")?.as_deref() {
            None | Some("auto") => StepMode::Auto,
            Some("dialog") => StepMode::Dialog,
            Some(_) => return Err(section.invalid("mode", "\"dialog\" or \"auto\"")),
        };
        let role = section
            .take_text("role")?
            .unwrap_or_else(|| DEFAULT_ROLE.to_owned());
        if step_of_the_task.is_none_or(|step| step.role != role) {
            refuse_role_without_acp_candidates(&role, section.location_of("role"), source.roles)?;
        }
        let when = commands_of_the_condition(&mut section)?;
        let gate = section.take_texts("gate")?.unwrap_or_default();
        if source.is_a_plan_of_a_task() && section.declares("base_gate") {
            return Err(SettingsError::BaseGateInAPlan {
                location: section.location_of("base_gate"),
            });
        }
        let is_in_the_base_gate = match section
            .take("base_gate")
            .map(|declared| declared.into_value())
        {
            None => true,
            Some(Value::Boolean(is_in_the_base_gate)) => is_in_the_base_gate,
            Some(_) => return Err(section.invalid("base_gate", "true or false")),
        };
        let quick = section.take_texts("quick")?;
        let approval = match section.take("approve").map(|approve| approve.into_value()) {
            None => None,
            Some(Value::Boolean(true)) => Some(Approval::ByDecisionMode),
            Some(Value::String(always)) if always == "always" => Some(Approval::Always),
            Some(_) => return Err(section.invalid("approve", "true or \"always\"")),
        };
        let on_fail = section.take_text("on_fail")?;
        if let Some(return_step) = &on_fail {
            if approval.is_none() {
                return Err(SettingsError::ReturnWithoutApproval {
                    location: section.location_of("on_fail"),
                });
            }
            if !is_among(earlier_steps, return_step) {
                return Err(SettingsError::ReturnNotToEarlierStep {
                    location: section.location_of("on_fail"),
                    step: return_step.clone(),
                });
            }
        }
        let max_returns = section.take_count("max_returns")?;
        let max_attempts = match section.take_count("max_attempts")? {
            None => DEFAULT_MAX_ATTEMPTS,
            Some(0) => return Err(section.invalid("max_attempts", "a whole number from 1")),
            Some(max_attempts) => max_attempts,
        };
        let gate_timeout_milliseconds = section.take_milliseconds("timeout")?;
        section.finish()?;
        Ok(Self {
            id,
            instruction,
            mode,
            role,
            when,
            gate,
            is_in_the_base_gate,
            quick,
            approval,
            on_fail,
            max_returns,
            max_attempts,
            gate_timeout_milliseconds,
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn instruction(&self) -> &str {
        &self.instruction
    }

    pub fn mode(&self) -> StepMode {
        self.mode
    }

    pub fn role(&self) -> &str {
        &self.role
    }

    pub fn when(&self) -> &[String] {
        &self.when
    }

    pub fn gate(&self) -> &[String] {
        &self.gate
    }

    pub fn is_in_the_base_gate(&self) -> bool {
        self.is_in_the_base_gate
    }

    pub fn quick(&self) -> Option<&[String]> {
        self.quick.as_deref()
    }

    pub fn approval(&self) -> Option<Approval> {
        self.approval
    }

    pub fn return_step(&self) -> &str {
        self.on_fail.as_deref().unwrap_or(&self.id)
    }

    pub fn max_returns(&self) -> Option<u32> {
        self.max_returns
    }

    pub fn max_attempts(&self) -> u32 {
        self.max_attempts
    }

    pub fn task_step(&self, quick_check_of_the_project: &[String]) -> TaskStep {
        TaskStep {
            id: self.id.clone(),
            instruction: self.instruction.clone(),
            mode: self.mode,
            role: self.role.clone(),
            when: self.when.clone(),
            gate: self.gate.clone(),
            quick: self.quick().unwrap_or(quick_check_of_the_project).to_vec(),
            approval: self.approval,
            return_step: self.return_step().to_owned(),
            max_returns: self.max_returns,
            max_attempts: self.max_attempts,
            gate_timeout_milliseconds: self.gate_timeout_milliseconds,
        }
    }
}

fn is_among(steps: &[Step], id: &str) -> bool {
    steps.iter().any(|step| step.id == id)
}

fn commands_of_the_condition(section: &mut TableReader<'_>) -> Result<Vec<String>, SettingsError> {
    let Some(condition) = section.take("when") else {
        return Ok(Vec::new());
    };
    if !condition.is_table() {
        return condition.into_texts();
    }
    Err(section
        .later_stage_refusal("when", &condition.into_value())
        .unwrap_or_else(|| section.invalid("when", "a list of strings")))
}

fn instruction_text(
    declared: String,
    location: FieldLocation,
    source: &StepSource<'_>,
) -> Result<String, SettingsError> {
    if !names_markdown_file(&declared) {
        return Ok(declared);
    }
    let path_from_the_directory = Path::new(&declared);
    if !stays_inside_its_directory(path_from_the_directory) {
        return Err(SettingsError::InvalidValue {
            location,
            expected: "text or a path to a Markdown file next to this one",
        });
    }
    let instruction_file = source.directory.join(path_from_the_directory);
    source
        .instructions
        .text_of(&instruction_file)
        .map_err(|source| SettingsError::UnreadableInstruction {
            location,
            path: instruction_file,
            source,
        })
}

fn names_markdown_file(declared: &str) -> bool {
    declared.ends_with(".md") && !declared.contains(char::is_whitespace)
}

fn stays_inside_its_directory(path: &Path) -> bool {
    path.components()
        .all(|component| matches!(component, Component::Normal(_)))
}

fn refuse_role_without_acp_candidates(
    role_name: &str,
    location: FieldLocation,
    roles: &Roles,
) -> Result<(), SettingsError> {
    let Some(role) = roles.role(role_name) else {
        return Err(SettingsError::UnknownRole {
            location,
            role: role_name.to_owned(),
        });
    };
    let has_model_agent = role
        .candidates()
        .iter()
        .any(|candidate| matches!(candidate, AgentDescription::Model(_)));
    match LaterStageField::of_model_agent_on_step_role() {
        Some(later_stage_field) if has_model_agent => {
            Err(SettingsError::of_later_stage(location, later_stage_field))
        }
        _ => Ok(()),
    }
}
