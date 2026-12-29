use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use super::JournalError;

const FILE_NAME: &str = "ledger.unfinished";

pub(super) struct UnfinishedLedger {
    path: PathBuf,
}

impl UnfinishedLedger {
    pub(super) fn of(journal_directory: &Path) -> Self {
        Self {
            path: journal_directory.join(FILE_NAME),
        }
    }

    pub(super) fn is_left(&self) -> bool {
        fs::symlink_metadata(&self.path).is_ok()
    }

    pub(super) fn begin(&self) -> Result<(), JournalError> {
        match File::create_new(&self.path) {
            Err(source) if source.kind() != io::ErrorKind::AlreadyExists => {
                Err(JournalError::io(&self.path)(source))
            }
            Ok(_) | Err(_) => Ok(()),
        }
    }

    pub(super) fn finish(&self) -> Result<(), JournalError> {
        match fs::remove_file(&self.path) {
            Err(source) if source.kind() != io::ErrorKind::NotFound => {
                Err(JournalError::io(&self.path)(source))
            }
            Ok(()) | Err(_) => Ok(()),
        }
    }
}
