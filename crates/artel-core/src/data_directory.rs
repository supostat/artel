mod config_revision;
mod data_directory_error;
mod project_directory;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub use config_revision::ConfigRevision;
pub use data_directory_error::DataDirectoryError;
pub use project_directory::ProjectDirectory;

const IGNORED_BY_GIT: &str = "\
/run/
/projects/*/journal/
/projects/*/bodies/
/projects/*/worktrees/
";

const GIT_SETTINGS_INDEPENDENT_OF_THE_USER: [&str; 8] = [
    "-c",
    "user.name=Artel",
    "-c",
    "user.email=artel@localhost",
    "-c",
    "commit.gpgsign=false",
    "-c",
    "core.hooksPath=/dev/null",
];

#[derive(Debug, Clone)]
pub struct DataDirectory {
    root: PathBuf,
}

impl DataDirectory {
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn initialize(root: impl Into<PathBuf>) -> Result<Self, DataDirectoryError> {
        let data_directory = Self::at(root);
        fs::create_dir_all(&data_directory.root)
            .map_err(DataDirectoryError::io(&data_directory.root))?;
        if !exists(&data_directory.root.join(".git"))? {
            data_directory.git(&["init", "--quiet", "--initial-branch=main"])?;
        }
        let gitignore = data_directory.root.join(".gitignore");
        if !exists(&gitignore)? {
            fs::write(&gitignore, IGNORED_BY_GIT).map_err(DataDirectoryError::io(&gitignore))?;
        }
        Ok(data_directory)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn workflows_directory(&self) -> PathBuf {
        self.root.join("workflows")
    }

    pub fn project_directory(&self, project: &str) -> Result<ProjectDirectory, DataDirectoryError> {
        ProjectDirectory::new(&self.root.join("projects"), project)
    }

    pub fn run_directory(&self) -> PathBuf {
        self.root.join("run")
    }

    pub fn operator_socket(&self) -> PathBuf {
        self.run_directory().join("operator.sock")
    }

    pub fn daemon_lock(&self) -> PathBuf {
        self.run_directory().join("arteld.lock")
    }

    pub fn tools_directory(&self) -> PathBuf {
        self.run_directory().join("tools")
    }

    fn git(&self, arguments: &[&str]) -> Result<String, DataDirectoryError> {
        let output = Command::new("git")
            .arg("-C")
            .arg(&self.root)
            .args(GIT_SETTINGS_INDEPENDENT_OF_THE_USER)
            .args(arguments)
            .output()
            .map_err(|source| DataDirectoryError::GitNotStarted { source })?;
        if !output.status.success() {
            return Err(DataDirectoryError::GitFailed {
                arguments: arguments.join(" "),
                directory: self.root.clone(),
                output: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

fn exists(path: &Path) -> Result<bool, DataDirectoryError> {
    path.try_exists().map_err(DataDirectoryError::io(path))
}
