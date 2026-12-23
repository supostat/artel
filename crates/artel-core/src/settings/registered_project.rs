use std::path::{Path, PathBuf};

use super::{SettingsError, TableReader};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisteredProject {
    name: String,
    path: PathBuf,
}

impl RegisteredProject {
    pub(super) fn read(name: String, mut section: TableReader<'_>) -> Result<Self, SettingsError> {
        let path = section.take_required("path")?.into_absolute_path()?;
        section.finish()?;
        Ok(Self { name, path })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}
