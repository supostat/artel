use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;

use crate::daemon_error::DaemonError;

pub struct DaemonLock {
    _locked_file: File,
}

impl DaemonLock {
    pub fn acquire(lock_file: &Path) -> Result<Self, DaemonError> {
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(lock_file)
            .map_err(DaemonError::io(lock_file))?;
        match file.try_lock() {
            Ok(()) => Ok(Self { _locked_file: file }),
            Err(TryLockError::WouldBlock) => Err(DaemonError::AnotherDaemonRuns {
                lock_file: lock_file.to_owned(),
            }),
            Err(TryLockError::Error(source)) => Err(DaemonError::io(lock_file)(source)),
        }
    }
}
