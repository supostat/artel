use toml::Table;

use super::{DecisionMode, FieldPlace, Roles, SettingsError, SharedSettings, TableReader};
use crate::data_directory::ProjectDirectory;

const DEFAULT_GATE_OUTPUT_TAIL: u32 = 200;

#[derive(Debug, Clone, PartialEq)]
pub struct ProjectSettings {
    worktree_section: Table,
    gate_output_tail: u32,
    roles: Roles,
    decision_mode: DecisionMode,
}

impl ProjectSettings {
    pub fn load(
        project_directory: &ProjectDirectory,
        shared_settings: &SharedSettings,
    ) -> Result<Self, SettingsError> {
        let config_file = project_directory.config_file();
        let mut document = TableReader::of_optional_file(&config_file, Some(FieldPlace::TopLevel))?;
        let worktree_section =
            match document.take_section("worktree", Some(FieldPlace::Worktree))? {
                Some(worktree_section) => worktree_section.into_fields_of_this_stage()?,
                None => Table::new(),
            };
        let gate_output_tail = match document.take_section("gate", Some(FieldPlace::Gate))? {
            Some(gate_section) => gate_output_tail_of(gate_section)?,
            None => DEFAULT_GATE_OUTPUT_TAIL,
        };
        let roles = shared_settings.roles().clone().with_declared(
            document.take_section("roles", None)?,
            shared_settings.agents_by_name(),
        )?;
        let decision_mode =
            DecisionMode::read(document.take_section("decisions", Some(FieldPlace::Decisions))?)?;
        document.finish()?;
        Ok(Self {
            worktree_section,
            gate_output_tail,
            roles,
            decision_mode,
        })
    }

    pub fn worktree_section(&self) -> &Table {
        &self.worktree_section
    }

    pub fn gate_output_tail(&self) -> u32 {
        self.gate_output_tail
    }

    pub fn roles(&self) -> &Roles {
        &self.roles
    }

    pub fn decision_mode(&self) -> DecisionMode {
        self.decision_mode
    }
}

fn gate_output_tail_of(mut gate_section: TableReader<'_>) -> Result<u32, SettingsError> {
    let output_tail = gate_section.take_count("output_tail")?;
    gate_section.finish()?;
    Ok(output_tail.unwrap_or(DEFAULT_GATE_OUTPUT_TAIL))
}
