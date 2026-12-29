use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use rustix::fs::OFlags;

use super::JournalError;

pub(super) struct AppendedFile {
    path: PathBuf,
    file: File,
    length_before: u64,
}

impl AppendedFile {
    pub(super) fn open(path: &Path) -> Result<Self, JournalError> {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits().cast_signed())
            .open(path)
            .map_err(JournalError::io(path))?;
        let length_before = file.metadata().map_err(JournalError::io(path))?.len();
        Ok(Self {
            path: path.to_owned(),
            file,
            length_before,
        })
    }

    pub(super) fn append(&mut self, content: &[u8]) -> Result<(), JournalError> {
        self.file.write_all(content).map_err(|source| {
            self.take_back();
            JournalError::io(&self.path)(source)
        })
    }

    pub(super) fn take_back(&self) {
        let _the_next_look_at_the_file_meets_what_is_left = self.file.set_len(self.length_before);
    }
}
