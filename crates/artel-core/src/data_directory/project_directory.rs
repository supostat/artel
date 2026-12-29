use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use super::DataDirectoryError;

const JOURNAL_DIRECTORY: &str = "journal";
const BODIES_DIRECTORY: &str = "bodies";
const WORKTREES_DIRECTORY: &str = "worktrees";
const STACK_STATES_BESIDE_THE_COPIES: &str = ".stack";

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

    pub(super) fn keeps_the_work_of_arteld_in(directory: &str) -> bool {
        [JOURNAL_DIRECTORY, BODIES_DIRECTORY, WORKTREES_DIRECTORY].contains(&directory)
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
        self.root.join(JOURNAL_DIRECTORY)
    }

    pub fn bodies_directory(&self) -> PathBuf {
        self.root.join(BODIES_DIRECTORY)
    }

    pub fn worktrees_directory(&self) -> PathBuf {
        self.root.join(WORKTREES_DIRECTORY)
    }

    pub fn stack_states_of_task(&self, task: u64) -> PathBuf {
        self.worktrees_directory()
            .join(STACK_STATES_BESIDE_THE_COPIES)
            .join(task.to_string())
    }

    pub fn stack_state(&self, task: u64, number: u64) -> PathBuf {
        self.stack_states_of_task(task)
            .join(format!("{}-{task}-{number}", self.name))
    }
}

fn is_single_directory_name(name: &str) -> bool {
    let mut components = Path::new(name).components();
    let first_component = components.next();
    let is_the_only_component = components.next().is_none();
    first_component == Some(Component::Normal(OsStr::new(name))) && is_the_only_component
}
