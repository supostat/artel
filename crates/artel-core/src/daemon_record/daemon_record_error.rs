use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum DaemonRecordError {
    #[error("the config directory {config_directory} has no absolute path: {source}")]
    ConfigDirectoryWithoutAPath {
        config_directory: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("record of arteld {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

impl DaemonRecordError {
    pub(super) fn io(path: &Path) -> impl FnOnce(io::Error) -> Self {
        move |source| Self::Io {
            path: path.to_owned(),
            source,
        }
    }
}
