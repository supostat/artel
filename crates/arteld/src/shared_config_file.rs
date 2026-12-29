use std::fs;
use std::io;

use artel_core::settings::SharedConfig;
use toml_edit::{DocumentMut, Item, Table, value};

use crate::daemon_error::DaemonError;

const PROJECTS_SECTION: &str = "projects";
const PATH_FIELD: &str = "path";
const SUFFIX_OF_THE_UNFINISHED_COPY: &str = "writing";

pub struct SharedConfigFile<'accepted> {
    accepted: &'accepted SharedConfig,
}

impl<'accepted> SharedConfigFile<'accepted> {
    pub fn holding(accepted: &'accepted SharedConfig) -> Self {
        Self { accepted }
    }

    pub fn register_project(
        &self,
        name: &str,
        repository: &str,
    ) -> Result<SharedConfig, DaemonError> {
        let file = self.accepted.file();
        let mut document = self
            .accepted
            .text()?
            .unwrap_or_default()
            .parse::<DocumentMut>()
            .map_err(|source| DaemonError::SharedConfigSyntax {
                file: file.to_owned(),
                source,
            })?;
        let projects = document
            .entry(PROJECTS_SECTION)
            .or_insert_with(section_named_only_by_its_subsections)
            .as_table_like_mut()
            .ok_or_else(|| DaemonError::ProjectsAreNotATable {
                file: file.to_owned(),
            })?;
        let mut project = Table::new();
        project.insert(PATH_FIELD, value(repository));
        projects.insert(name, Item::Table(project));
        let text = document.to_string();
        self.replace_with(&text)?;
        Ok(self.accepted.rewritten_as(text))
    }

    fn replace_with(&self, text: &str) -> Result<(), DaemonError> {
        let file = self.accepted.file();
        let file_behind_the_links = match fs::canonicalize(file) {
            Ok(file_behind_the_links) => file_behind_the_links,
            Err(source) if source.kind() == io::ErrorKind::NotFound => {
                if let Some(config_directory) = file.parent() {
                    fs::create_dir_all(config_directory)
                        .map_err(DaemonError::io(config_directory))?;
                }
                file.to_owned()
            }
            Err(source) => return Err(DaemonError::io(file)(source)),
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
