use artel_proto::UnreadableSource;

use crate::data_directory::{AcceptedFiles, ProjectDirectory};
use crate::settings::{Roles, SettingsError};
use crate::workflow::WorkflowTemplate;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectGates {
    pub(super) commands: Vec<String>,
    pub(super) unreadable_templates: Vec<UnreadableSource>,
}

impl ProjectGates {
    pub fn read(
        project_directory: &ProjectDirectory,
        accepted_files: &AcceptedFiles,
        roles: &Roles,
    ) -> Result<Self, SettingsError> {
        let mut gates = Self::default();
        for name in WorkflowTemplate::names_in_the_project(project_directory, accepted_files)? {
            match WorkflowTemplate::of_the_project(&name, project_directory, accepted_files, roles)
            {
                Ok(template) => {
                    for command in template.base_gate() {
                        if !gates.commands.contains(&command) {
                            gates.commands.push(command);
                        }
                    }
                }
                Err(refusal) => gates.unreadable_templates.push(UnreadableSource {
                    file: format!("workflows/{name}.toml"),
                    reason: refusal.to_string(),
                }),
            }
        }
        Ok(gates)
    }
}
