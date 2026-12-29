use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use super::JournalError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FileStamp {
    pub(super) length: u64,
    pub(super) inode: u64,
    changed_at: (i64, i64),
}

impl FileStamp {
    pub(super) fn of(path: &Path) -> Result<Option<Self>, JournalError> {
        match fs::symlink_metadata(path) {
            Ok(metadata) => Ok(Some(Self {
                length: metadata.len(),
                inode: metadata.ino(),
                changed_at: (metadata.ctime(), metadata.ctime_nsec()),
            })),
            Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(JournalError::io(path)(source)),
        }
    }
}
