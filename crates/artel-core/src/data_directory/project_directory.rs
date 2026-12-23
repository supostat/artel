use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use super::DataDirectoryError;

#[derive(Debug, Clone)]
pub struct ProjectDirectory {
    name: String,
    root: PathBuf,
}

impl ProjectDirectory {
    pub(super) fn new(projects_directory: &Path, name: &str) -> Result<Self, DataDirectoryError> {
        if !is_single_directory_name(name) {
            return Err(DataDirectoryError::InvalidProjectName {
                name: name.to_owned(),
            });
        }
        Ok(Self {
            name: name.to_owned(),
            root: projects_directory.join(name),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn config_file(&self) -> PathBuf {
        self.root.join("config.toml")
    }

    pub fn workflows_directory(&self) -> PathBuf {
        self.root.join("workflows")
    }

    pub fn journal_directory(&self) -> PathBuf {
        self.root.join("journal")
    }

    pub fn bodies_directory(&self) -> PathBuf {
        self.root.join("bodies")
    }

    pub fn worktrees_directory(&self) -> PathBuf {
        self.root.join("worktrees")
    }
}

fn is_single_directory_name(name: &str) -> bool {
    let mut components = Path::new(name).components();
    let first_component = components.next();
    let is_the_only_component = components.next().is_none();
    first_component == Some(Component::Normal(OsStr::new(name))) && is_the_only_component
}
