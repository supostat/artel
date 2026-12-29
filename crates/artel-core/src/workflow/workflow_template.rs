use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::Step;
use super::instruction_source::InstructionSource;
use super::step_source::StepSource;
use crate::data_directory::{AcceptedFiles, ProjectDirectory};
use crate::settings::{Roles, SettingsError, TableReader};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowTemplate {
    name: String,
    description: Option<String>,
    steps: Vec<Step>,
}

impl WorkflowTemplate {
    pub fn find(
        name: &str,
        project_directory: &ProjectDirectory,
        accepted_files: &AcceptedFiles,
        roles: &Roles,
    ) -> Result<Self, SettingsError> {
        if !is_single_file_name(name) {
            return Err(SettingsError::InvalidTemplateName {
                name: name.to_owned(),
            });
        }
        let directories_in_search_order = [
            project_directory.workflows_directory(),
            accepted_files.data_directory().workflows_directory(),
        ];
        for template_directory in &directories_in_search_order {
            if let Some(template) =
                Self::in_directory(template_directory, name, accepted_files, roles)?
            {
                return Ok(template);
            }
        }
        Err(Self::not_found(name, &directories_in_search_order))
    }

    pub fn names_in_the_project(
        project_directory: &ProjectDirectory,
        accepted_files: &AcceptedFiles,
    ) -> Result<Vec<String>, SettingsError> {
        let template_directory = project_directory.workflows_directory();
        let mut names: Vec<String> = accepted_files
            .names_in(&template_directory)
            .map_err(SettingsError::io(&template_directory))?
            .into_iter()
            .filter_map(|file_name| file_name.strip_suffix(".toml"))
            .map(str::to_owned)
            .collect();
        names.sort();
        Ok(names)
    }

    pub fn of_the_project(
        name: &str,
        project_directory: &ProjectDirectory,
        accepted_files: &AcceptedFiles,
        roles: &Roles,
    ) -> Result<Self, SettingsError> {
        let template_directory = project_directory.workflows_directory();
        Self::in_directory(&template_directory, name, accepted_files, roles)?
            .ok_or_else(|| Self::not_found(name, &[template_directory]))
    }

    fn in_directory(
        template_directory: &Path,
        name: &str,
        accepted_files: &AcceptedFiles,
        roles: &Roles,
    ) -> Result<Option<Self>, SettingsError> {
        let template_file = file_of_the_template(name, template_directory);
        let Some(text) = accepted_files
            .text_of(&template_file)
            .map_err(SettingsError::io(&template_file))?
        else {
            return Ok(None);
        };
        let mut document = TableReader::of_text(&template_file, text, None)?;
        if document.take_required("name")?.into_text()? != name {
            return Err(document.invalid("name", "the file name without `.toml`"));
        }
        let description = document.take_text("description")?;
        let source = StepSource {
            directory: template_directory,
            instructions: InstructionSource::AcceptedFiles(accepted_files),
            roles,
            steps_of_the_task: None,
        };
        Ok(Some(Self {
            name: name.to_owned(),
            description,
            steps: source.steps_in(document)?,
        }))
    }

    fn not_found(name: &str, template_directories: &[PathBuf]) -> SettingsError {
        SettingsError::TemplateNotFound {
            name: name.to_owned(),
            searched: template_directories
                .iter()
                .map(|template_directory| file_of_the_template(name, template_directory))
                .collect(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    pub fn has_a_gate(&self) -> bool {
        self.steps.iter().any(|step| !step.gate().is_empty())
    }

    pub fn base_gate(&self) -> Vec<String> {
        let mut commands: Vec<String> = Vec::new();
        for step in self.steps.iter().filter(|step| step.is_in_the_base_gate()) {
            for command in step.gate() {
                if !commands.contains(command) {
                    commands.push(command.clone());
                }
            }
        }
        commands
    }
}

fn file_of_the_template(name: &str, template_directory: &Path) -> PathBuf {
    template_directory.join(format!("{name}.toml"))
}

fn is_single_file_name(name: &str) -> bool {
    Path::new(name).file_name() == Some(OsStr::new(name))
}
