use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::daemon_record_error::DaemonRecordError;
use super::keeper_note::KeeperNote;
use super::record_file::RecordFile;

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
        let entries = match fs::read_dir(&self.directory) {
            Ok(entries) => entries,
            Err(failure) if is_absence(&failure) => return Ok(Vec::new()),
            Err(failure) => return Err(DaemonRecordError::io(&self.directory)(failure)),
        };
        let mut notes = Vec::new();
        for entry in entries {
            let entry = entry.map_err(DaemonRecordError::io(&self.directory))?;
            if let Ok(name) = entry.file_name().into_string() {
                notes.extend(self.note_in_the_file(&name));
            }
        }
        notes.sort_by_key(|note| (note.started_at, note.pid));
        Ok(notes)
    }

    fn note_in_the_file(&self, name: &str) -> Option<KeeperNote> {
        let content = RecordFile::new(&self.directory, name).content()?;
        KeeperNote::written_in(&content).filter(|note| note.name_of_the_file() == name)
    }

    fn file_of(&self, note: &KeeperNote) -> RecordFile {
        RecordFile::new(&self.directory, &note.name_of_the_file())
    }
}

fn is_absence(failure: &io::Error) -> bool {
    failure.kind() == io::ErrorKind::NotFound
}

fn is_absence_of_a_file(failure: &io::Error) -> bool {
    is_absence(failure) || failure.kind() == io::ErrorKind::NotADirectory
}
