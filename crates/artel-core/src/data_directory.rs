mod accepted_files;
mod committed_file;
mod composed_path;
mod config_revision;
mod data_directory_error;
mod data_repository;
mod found_file;
mod found_files;
mod project_directory;

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

pub use accepted_files::AcceptedFiles;
pub(crate) use committed_file::CommittedFile;
pub use config_revision::ConfigRevision;
pub use data_directory_error::DataDirectoryError;
pub(crate) use data_repository::DataRepository;
pub use found_file::FoundFile;
pub use found_files::FoundFiles;
pub use project_directory::ProjectDirectory;

const IGNORED_BY_GIT: &str = "\
/run/
/projects/*/journal/
/projects/*/bodies/
/projects/*/worktrees/
";

const GIT_DIRECTORY: &str = ".git";
const FILE_WITH_GIT_RULES: &str = ".gitignore";
const PROJECTS_DIRECTORY: &str = "projects";
const RUN_DIRECTORY: &str = "run";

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
        if !exists(&data_directory.root.join(GIT_DIRECTORY))? {
            data_directory
                .repository()
                .answer(&["init", "--quiet", "--initial-branch=main"])?;
        }
        let gitignore = data_directory.root.join(FILE_WITH_GIT_RULES);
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
        ProjectDirectory::new(&self.root.join(PROJECTS_DIRECTORY), project)
    }

    pub fn projects_with_a_journal(&self) -> Result<Vec<String>, DataDirectoryError> {
        let projects_directory = self.root.join(PROJECTS_DIRECTORY);
        let entries = match fs::read_dir(&projects_directory) {
            Ok(entries) => entries,
            Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => return Err(DataDirectoryError::io(&projects_directory)(source)),
        };
        let mut projects = Vec::new();
        for entry in entries {
            let entry = entry.map_err(DataDirectoryError::io(&projects_directory))?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let leads_to_a_directory = match fs::metadata(entry.path()) {
                Ok(metadata) => metadata.is_dir(),
                Err(source) if source.kind() == io::ErrorKind::NotFound => false,
                Err(source) => return Err(DataDirectoryError::io(&entry.path())(source)),
            };
            if leads_to_a_directory && exists(&self.project_directory(&name)?.journal_directory())?
            {
                projects.push(name);
            }
        }
        projects.sort();
        Ok(projects)
    }

    pub fn project_of(path_in_the_data_directory: &Path) -> Option<&str> {
        path_in_the_data_directory
            .strip_prefix(PROJECTS_DIRECTORY)
            .ok()?
            .iter()
            .next()?
            .to_str()
    }

    pub fn run_directory(&self) -> PathBuf {
        self.root.join(RUN_DIRECTORY)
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

    pub(crate) fn repository(&self) -> DataRepository<'_> {
        DataRepository::at(&self.root)
    }
}

fn never_holds_accepted_files(path_in_the_data_directory: &Path) -> bool {
    let names: Vec<&str> = path_in_the_data_directory
        .components()
        .filter_map(|component| match component {
            Component::Normal(name) => name.to_str(),
            _ => None,
        })
        .collect();
    match names.as_slice() {
        [.., name] if name.eq_ignore_ascii_case(GIT_DIRECTORY) => true,
        [name] => *name == RUN_DIRECTORY,
        [PROJECTS_DIRECTORY, _, name] => ProjectDirectory::keeps_the_work_of_arteld_in(name),
        _ => false,
    }
}

fn exists(path: &Path) -> Result<bool, DataDirectoryError> {
    path.try_exists().map_err(DataDirectoryError::io(path))
}
