use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::Path;

use super::Step;
use crate::data_directory::{DataDirectory, ProjectDirectory};
use crate::settings::{FieldPlace, Roles, SettingsError, TableReader};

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
        data_directory: &DataDirectory,
        roles: &Roles,
    ) -> Result<Self, SettingsError> {
        if !is_single_file_name(name) {
            return Err(SettingsError::InvalidTemplateName {
                name: name.to_owned(),
            });
        }
        let file_name = format!("{name}.toml");
        let directories_in_search_order = [
            project_directory.workflows_directory(),
            data_directory.workflows_directory(),
        ];
        for template_directory in &directories_in_search_order {
            let template_file = template_directory.join(&file_name);
            if template_file
                .try_exists()
                .map_err(SettingsError::io(&template_file))?
            {
                return Self::read(name, &template_file, template_directory, roles);
            }
        }
        Err(SettingsError::TemplateNotFound {
            name: name.to_owned(),
            searched: directories_in_search_order
                .iter()
                .map(|template_directory| template_directory.join(&file_name))
                .collect(),
        })
    }

    pub fn names_in_the_project(
        project_directory: &ProjectDirectory,
    ) -> Result<Vec<String>, SettingsError> {
        let template_directory = project_directory.workflows_directory();
        let entries = match fs::read_dir(&template_directory) {
            Ok(entries) => entries,
            Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => return Err(SettingsError::io(&template_directory)(source)),
        };
        let mut names = Vec::new();
        for entry in entries {
            let entry = entry.map_err(SettingsError::io(&template_directory))?;
            if let Some(name) = entry
                .file_name()
                .to_str()
                .and_then(|file_name| file_name.strip_suffix(".toml"))
            {
                names.push(name.to_owned());
            }
        }
        names.sort();
        Ok(names)
    }

    pub fn of_the_project(
        name: &str,
        project_directory: &ProjectDirectory,
        roles: &Roles,
    ) -> Result<Self, SettingsError> {
        let template_directory = project_directory.workflows_directory();
        let template_file = template_directory.join(format!("{name}.toml"));
        Self::read(name, &template_file, &template_directory, roles)
    }

    fn read(
        name: &str,
        template_file: &Path,
        template_directory: &Path,
        roles: &Roles,
    ) -> Result<Self, SettingsError> {
        let mut document = TableReader::of_file(template_file, None)?;
        if document.take_required("name")?.into_text()? != name {
            return Err(document.invalid("name", "the file name without `.toml`"));
        }
        let description = document.take_text("description")?;
        let step_sections = document
            .take_required("step")?
            .into_section_list(Some(FieldPlace::Step))?;
        if step_sections.is_empty() {
            return Err(document.invalid("step", "at least one step"));
        }
        document.finish()?;
        let mut steps = Vec::new();
        for step_section in step_sections {
            steps.push(Step::read(step_section, template_directory, &steps, roles)?);
        }
        Ok(Self {
            name: name.to_owned(),
            description,
            steps,
        })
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

fn is_single_file_name(name: &str) -> bool {
    Path::new(name).file_name() == Some(OsStr::new(name))
}
