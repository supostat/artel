use std::ffi::OsString;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::private_directory::create_private_directory;
use crate::put_aside::put_aside;
use crate::regular_file::regular_file_at;
use crate::replaced_file::replace_the_file;

const PERMISSIONS: u32 = 0o600;
pub(super) const FOREIGN: &str = "foreign";

pub(crate) struct RecordFile {
    directory: PathBuf,
    name: OsString,
}

impl RecordFile {
    pub(super) fn new(directory: &Path, name: impl Into<OsString>) -> Self {
        Self {
            directory: directory.to_owned(),
            name: name.into(),
        }
    }

    pub(crate) fn path(&self) -> PathBuf {
        self.directory.join(&self.name)
    }

    pub(crate) fn content(&self) -> Option<Vec<u8>> {
        let path = self.path();
        fs::symlink_metadata(&path)
            .ok()
            .filter(fs::Metadata::is_file)?;
        let mut content = Vec::new();
        regular_file_at(&path)
            .and_then(|mut file| file.read_to_end(&mut content))
            .ok()?;
        Some(content)
    }

    pub(crate) fn write(&self, content: &[u8]) -> io::Result<()> {
        if self.replace(content).is_ok() {
            return Ok(());
        }
        self.clear_the_place()?;
        self.replace(content)
    }

    pub(crate) fn remove(&self) -> io::Result<()> {
        fs::remove_file(self.path())
    }

    pub(super) fn put_aside(&self) -> io::Result<()> {
        let path = self.path();
        put_aside(&path, &path.with_added_extension(FOREIGN))
    }

    fn replace(&self, content: &[u8]) -> io::Result<()> {
        replace_the_file(&self.directory, &self.name, content, PERMISSIONS)?;
        Ok(())
    }

    fn clear_the_place(&self) -> io::Result<()> {
        create_private_directory(&self.directory)?;
        if fs::symlink_metadata(self.path()).is_ok_and(|metadata| metadata.is_dir()) {
            self.put_aside()?;
        }
        Ok(())
    }
}
