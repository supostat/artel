use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::daemon_record_error::DaemonRecordError;
use super::keeper_note::KeeperNote;
use super::record_file::{FOREIGN, RecordFile};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeeperNotes {
    directory: PathBuf,
}

impl KeeperNotes {
    pub fn in_directory(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    pub fn write(&self, note: &KeeperNote) -> Result<(), DaemonRecordError> {
        let file = self.file_of(note);
        file.write(note.as_written().as_bytes())
            .map_err(DaemonRecordError::io(&file.path()))
    }

    pub fn hold(&self, note: &KeeperNote) -> bool {
        !fs::symlink_metadata(self.file_of(note).path())
            .is_err_and(|failure| is_absence_of_a_file(&failure))
    }

    pub fn remove(&self, note: &KeeperNote) -> Result<(), DaemonRecordError> {
        let file = self.file_of(note);
        match file.remove() {
            Err(failure) if !is_absence_of_a_file(&failure) => {
                Err(DaemonRecordError::io(&file.path())(failure))
            }
            _ => Ok(()),
        }
    }

    pub fn read(&self) -> Result<Vec<KeeperNote>, DaemonRecordError> {
        let mut notes: Vec<KeeperNote> = self
            .names()?
            .iter()
            .filter_map(|name| self.note_in_the_file(name))
            .collect();
        notes.sort_by_key(|note| (note.started_at, note.pid));
        Ok(notes)
    }

    pub fn unreadable(&self) -> Result<BTreeSet<OsString>, DaemonRecordError> {
        let mut names = self.names()?;
        names.retain(|name| self.note_in_the_file(name).is_none() && self.has_a_file_named(name));
        Ok(names)
    }

    pub fn put_aside_the_unreadable(&self, name: &OsStr) -> Result<(), DaemonRecordError> {
        let file = RecordFile::new(&self.directory, name);
        match file.put_aside() {
            Err(failure) if !is_absence_of_a_file(&failure) => {
                Err(DaemonRecordError::io(&file.path())(failure))
            }
            _ => Ok(()),
        }
    }

    fn names(&self) -> Result<BTreeSet<OsString>, DaemonRecordError> {
        let entries = match fs::read_dir(&self.directory) {
            Ok(entries) => entries,
            Err(failure) if is_absence(&failure) => return Ok(BTreeSet::new()),
            Err(failure) => return Err(DaemonRecordError::io(&self.directory)(failure)),
        };
        let mut names = BTreeSet::new();
        for entry in entries {
            let name = entry
                .map_err(DaemonRecordError::io(&self.directory))?
                .file_name();
            if !is_hidden(&name) && !was_put_aside(&name) {
                names.insert(name);
            }
        }
        Ok(names)
    }

    fn note_in_the_file(&self, name: &OsStr) -> Option<KeeperNote> {
        let content = RecordFile::new(&self.directory, name).content()?;
        KeeperNote::written_in(&content).filter(|note| name == note.name_of_the_file().as_str())
    }

    fn has_a_file_named(&self, name: &OsStr) -> bool {
        fs::symlink_metadata(self.directory.join(name)).is_ok()
    }

    fn file_of(&self, note: &KeeperNote) -> RecordFile {
        RecordFile::new(&self.directory, note.name_of_the_file())
    }
}

fn is_hidden(name: &OsStr) -> bool {
    name.as_encoded_bytes().starts_with(b".")
}

fn was_put_aside(name: &OsStr) -> bool {
    name.as_encoded_bytes()
        .split(|byte| *byte == b'.')
        .any(|part| part == FOREIGN.as_bytes())
}

fn is_absence(failure: &io::Error) -> bool {
    failure.kind() == io::ErrorKind::NotFound
}

fn is_absence_of_a_file(failure: &io::Error) -> bool {
    is_absence(failure) || failure.kind() == io::ErrorKind::NotADirectory
}
