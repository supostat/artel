use std::path::{Path, PathBuf};

use crate::data_directory::DataDirectory;

const PLACE_NO_ACCEPTED_FILE_TAKES: &str = "run/shared-config.toml";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PlaceOfTheFile {
    SharedConfig { file: PathBuf },
    InTheDataDirectory { path: PathBuf },
}

impl PlaceOfTheFile {
    pub(super) fn name(&self) -> &Path {
        match self {
            Self::SharedConfig { file } => file,
            Self::InTheDataDirectory { path } => path,
        }
    }

    pub(super) fn in_a_snapshot(&self) -> &Path {
        match self {
            Self::SharedConfig { .. } => Path::new(PLACE_NO_ACCEPTED_FILE_TAKES),
            Self::InTheDataDirectory { path } => path,
        }
    }

    pub(super) fn on_the_disk(&self, data_directory: &DataDirectory) -> PathBuf {
        data_directory.root().join(self.name())
    }

    pub(super) fn only_project(&self) -> Option<&str> {
        match self {
            Self::SharedConfig { .. } => None,
            Self::InTheDataDirectory { path } => DataDirectory::project_of(path),
        }
    }
}
