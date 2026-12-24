use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::{AgentDescription, FieldPlace, RegisteredProject, Roles, SettingsError, TableReader};

pub const DEFAULT_CONFIG_DIRECTORY_IN_HOME: &str = ".config/artel";

const CONFIG_FILE_NAME: &str = "config.toml";
const DEFAULT_DATA_DIRECTORY_IN_HOME: &str = ".local/share/artel";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedSettings {
    data_directory: PathBuf,
    agents: BTreeMap<String, AgentDescription>,
    roles: Roles,
    projects: BTreeMap<String, RegisteredProject>,
}

impl SharedSettings {
    pub fn config_file_in(config_directory: &Path) -> PathBuf {
        config_directory.join(CONFIG_FILE_NAME)
    }

    pub fn load(config_directory: &Path, home_directory: &Path) -> Result<Self, SettingsError> {
        let config_file = Self::config_file_in(config_directory);
        let mut document = TableReader::of_optional_file(&config_file, Some(FieldPlace::TopLevel))?;
        let data_directory = document
            .take_absolute_path("data_dir")?
            .unwrap_or_else(|| home_directory.join(DEFAULT_DATA_DIRECTORY_IN_HOME));
        let mut agents = BTreeMap::new();
        for (name, section) in document.take_named_sections("agents", None)? {
            agents.insert(name.clone(), AgentDescription::read(name, section)?);
        }
        let roles =
            Roles::default().with_declared(document.take_section("roles", None)?, &agents)?;
        let mut projects = BTreeMap::new();
        for (name, section) in
            document.take_named_sections("projects", Some(FieldPlace::RegisteredProject))?
        {
            projects.insert(name.clone(), RegisteredProject::read(name, section)?);
        }
        document.finish()?;
        Ok(Self {
            data_directory,
            agents,
            roles,
            projects,
        })
    }

    pub fn data_directory(&self) -> &Path {
        &self.data_directory
    }

    pub fn agents(&self) -> impl Iterator<Item = &AgentDescription> {
        self.agents.values()
    }

    pub fn agent(&self, name: &str) -> Option<&AgentDescription> {
        self.agents.get(name)
    }

    pub fn roles(&self) -> &Roles {
        &self.roles
    }

    pub fn projects(&self) -> impl Iterator<Item = &RegisteredProject> {
        self.projects.values()
    }

    pub fn project(&self, name: &str) -> Option<&RegisteredProject> {
        self.projects.get(name)
    }

    pub(super) fn agents_by_name(&self) -> &BTreeMap<String, AgentDescription> {
        &self.agents
    }
}
