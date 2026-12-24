use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use artel_core::settings::SharedSettings;
use sha2::{Digest, Sha256};
use toml_edit::{DocumentMut, Item, Table, value};

use crate::daemon_error::DaemonError;

const PROJECTS_SECTION: &str = "projects";
const PATH_FIELD: &str = "path";
const SUFFIX_OF_THE_UNFINISHED_COPY: &str = "writing";

pub struct SharedConfigFile {
    path: PathBuf,
}

impl SharedConfigFile {
    pub fn in_directory(config_directory: &Path) -> Self {
        Self {
            path: SharedSettings::config_file_in(config_directory),
        }
    }

    pub fn sha256(&self) -> Result<Option<String>, DaemonError> {
        let Some(text) = self.text()? else {
            return Ok(None);
        };
        let digest = Sha256::digest(text.as_bytes());
        Ok(Some(
            digest.iter().map(|byte| format!("{byte:02x}")).collect(),
        ))
    }

    pub fn register_project(&self, name: &str, repository: &str) -> Result<(), DaemonError> {
        let mut document = self
            .text()?
            .unwrap_or_default()
            .parse::<DocumentMut>()
            .map_err(|source| DaemonError::SharedConfigSyntax {
                file: self.path.clone(),
                source,
            })?;
        let projects = document
            .entry(PROJECTS_SECTION)
            .or_insert_with(section_named_only_by_its_subsections)
            .as_table_like_mut()
            .ok_or_else(|| DaemonError::ProjectsAreNotATable {
                file: self.path.clone(),
            })?;
        let mut project = Table::new();
        project.insert(PATH_FIELD, value(repository));
        projects.insert(name, Item::Table(project));
        self.replace_with(&document.to_string())
    }

    fn text(&self) -> Result<Option<String>, DaemonError> {
        match fs::read_to_string(&self.path) {
            Ok(text) => Ok(Some(text)),
            Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(DaemonError::io(&self.path)(source)),
        }
    }

    fn replace_with(&self, text: &str) -> Result<(), DaemonError> {
        let file_behind_the_links = match fs::canonicalize(&self.path) {
            Ok(file_behind_the_links) => file_behind_the_links,
            Err(source) if source.kind() == io::ErrorKind::NotFound => {
                if let Some(config_directory) = self.path.parent() {
                    fs::create_dir_all(config_directory)
                        .map_err(DaemonError::io(config_directory))?;
                }
                self.path.clone()
            }
            Err(source) => return Err(DaemonError::io(&self.path)(source)),
        };
        let unfinished_copy =
            file_behind_the_links.with_added_extension(SUFFIX_OF_THE_UNFINISHED_COPY);
        fs::write(&unfinished_copy, text).map_err(DaemonError::io(&unfinished_copy))?;
        match fs::metadata(&file_behind_the_links) {
            Ok(metadata) => fs::set_permissions(&unfinished_copy, metadata.permissions())
                .map_err(DaemonError::io(&unfinished_copy))?,
            Err(source) if source.kind() == io::ErrorKind::NotFound => {}
            Err(source) => return Err(DaemonError::io(&file_behind_the_links)(source)),
        }
        fs::rename(&unfinished_copy, &file_behind_the_links)
            .map_err(DaemonError::io(&file_behind_the_links))
    }
}

fn section_named_only_by_its_subsections() -> Item {
    let mut section = Table::new();
    section.set_implicit(true);
    Item::Table(section)
}
