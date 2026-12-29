use std::fs::{self, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

const PERMISSIONS: u32 = 0o777;
const OWNER_READS_AND_WRITES: u32 = 0o600;
const EVERYONE_READS: u32 = 0o444;
const EVERYONE_EXECUTES: u32 = 0o111;
const BITS_BETWEEN_READING_AND_EXECUTING: u32 = 2;

pub(super) struct FilePutBack {
    path: PathBuf,
}

impl FilePutBack {
    pub(super) fn at(path: PathBuf) -> Self {
        Self { path }
    }

    pub(super) fn take_away(&self) -> io::Result<()> {
        match fs::remove_file(&self.path) {
            Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }

    pub(super) fn with_content(&self, content: &[u8], executable: bool) -> io::Result<()> {
        let permissions = self.permissions(executable);
        let mut unfinished_copy = tempfile::NamedTempFile::new_in(self.directory()?)?;
        unfinished_copy.write_all(content)?;
        unfinished_copy.as_file().set_permissions(permissions)?;
        self.make_room()?;
        unfinished_copy.persist(&self.path)?;
        Ok(())
    }

    pub(super) fn with_a_link_to(&self, target: &Path) -> io::Result<()> {
        let unfinished_link = tempfile::Builder::new()
            .make_in(self.directory()?, |path| symlink(target, path))?
            .into_temp_path();
        self.make_room()?;
        unfinished_link.persist(&self.path)?;
        Ok(())
    }

    fn directory(&self) -> io::Result<&Path> {
        let directory = self
            .path
            .parent()
            .ok_or_else(|| io::Error::other("it has no directory"))?;
        fs::create_dir_all(directory)?;
        Ok(directory)
    }

    fn permissions(&self, executable: bool) -> Permissions {
        let given_now = fs::symlink_metadata(&self.path)
            .ok()
            .filter(fs::Metadata::is_file)
            .map_or(0, |metadata| metadata.permissions().mode() & PERMISSIONS);
        let without_executing = (given_now | OWNER_READS_AND_WRITES) & !EVERYONE_EXECUTES;
        let executing = (without_executing & EVERYONE_READS) >> BITS_BETWEEN_READING_AND_EXECUTING;
        Permissions::from_mode(if executable {
            without_executing | executing
        } else {
            without_executing
        })
    }

    fn make_room(&self) -> io::Result<()> {
        if fs::symlink_metadata(&self.path).is_ok_and(|metadata| metadata.is_dir()) {
            return remove_directories_without_files(&self.path);
        }
        Ok(())
    }
}

fn remove_directories_without_files(directory: &Path) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            remove_directories_without_files(&entry.path())?;
        }
    }
    fs::remove_dir(directory)
}
