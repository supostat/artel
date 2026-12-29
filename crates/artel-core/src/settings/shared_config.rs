use std::path::{Path, PathBuf};

use super::SettingsError;
use crate::data_directory::FoundFile;

const CONFIG_FILE_NAME: &str = "config.toml";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedConfig {
    file: PathBuf,
    found: Option<FoundFile>,
}

impl SharedConfig {
    pub fn on_the_disk(config_directory: &Path) -> Self {
        let file = config_directory.join(CONFIG_FILE_NAME);
        Self {
            found: FoundFile::at(&file),
            file,
        }
    }

    pub(crate) fn found_on_the_disk(&self) -> Self {
        Self {
            found: FoundFile::at(&self.file),
            file: self.file.clone(),
        }
    }

    pub(crate) fn found(&self) -> Option<&FoundFile> {
        self.found.as_ref()
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    pub fn text(&self) -> Result<Option<&str>, SettingsError> {
        self.found
            .as_ref()
            .map(FoundFile::text)
            .transpose()
            .map_err(SettingsError::io(&self.file))
    }

    pub fn rewritten_as(&self, text: String) -> Self {
        let executable = matches!(
            self.found,
            Some(FoundFile::Read {
                executable: true,
                ..
            })
        );
        Self {
            file: self.file.clone(),
            found: Some(FoundFile::Read {
                content: text.into_bytes(),
                executable,
            }),
        }
    }

    pub fn sha256(&self) -> Option<String> {
        self.found.as_ref()?.sha256()
    }
}
