mod accepted_settings;
mod daemon_record_error;
mod record_file;

use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{self, Path, PathBuf};

use crate::fingerprint::Fingerprint;
use crate::private_directory::create_private_directory;

pub use accepted_settings::AcceptedSettings;
pub use daemon_record_error::DaemonRecordError;
pub(crate) use record_file::RecordFile;

const RECORDS_IN_HOME: &str = ".local/state/artel";
const DATA_DIRECTORY_FILE: &str = "data-directory";
const ACCEPTED_SETTINGS_FILE: &str = "accepted-settings";
const JOURNALS_DIRECTORY: &str = "journals";

pub struct DaemonRecord {
    directory: PathBuf,
    data_directory: Option<PathBuf>,
}

impl DaemonRecord {
    pub fn read(config_directory: &Path, home_directory: &Path) -> Result<Self, DaemonRecordError> {
        let directory = home_directory
            .join(RECORDS_IN_HOME)
            .join(name_for(config_directory)?);
        let data_directory = file_with_the_data_directory(&directory)
            .content()
            .and_then(path_written_in);
        Ok(Self {
            directory,
            data_directory,
        })
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    pub fn data_directory(&self) -> Option<&Path> {
        self.data_directory.as_deref()
    }

    pub fn keep_the_data_directory(
        &mut self,
        data_directory: &Path,
    ) -> Result<(), DaemonRecordError> {
        create_private_directory(&self.directory)
            .map_err(DaemonRecordError::io(&self.directory))?;
        if self.data_directory() == Some(data_directory) {
            return Ok(());
        }
        let file = file_with_the_data_directory(&self.directory);
        file.write(&[data_directory.as_os_str().as_bytes(), b"\n"].concat())
            .map_err(DaemonRecordError::io(&file.path()))?;
        self.data_directory = Some(data_directory.to_owned());
        Ok(())
    }

    pub fn accepted_settings(&self) -> Option<AcceptedSettings> {
        AcceptedSettings::written_in(&self.file_with_the_accepted_settings().content()?)
    }

    pub fn keep_the_accepted_settings(
        &self,
        accepted_settings: &AcceptedSettings,
    ) -> Result<(), DaemonRecordError> {
        let file = self.file_with_the_accepted_settings();
        file.write(accepted_settings.as_written().as_bytes())
            .map_err(DaemonRecordError::io(&file.path()))
    }

    pub fn end_of_the_journal(&self, project: &str) -> PathBuf {
        self.file_with_the_end_of_the_journal(project).path()
    }

    fn file_with_the_accepted_settings(&self) -> RecordFile {
        RecordFile::new(&self.directory, ACCEPTED_SETTINGS_FILE)
    }

    pub(crate) fn file_with_the_end_of_the_journal(&self, project: &str) -> RecordFile {
        RecordFile::new(&self.directory.join(JOURNALS_DIRECTORY), project)
    }
}

fn file_with_the_data_directory(directory: &Path) -> RecordFile {
    RecordFile::new(directory, DATA_DIRECTORY_FILE)
}

fn name_for(config_directory: &Path) -> Result<String, DaemonRecordError> {
    let absolute_path = path::absolute(config_directory).map_err(|source| {
        DaemonRecordError::ConfigDirectoryWithoutAPath {
            config_directory: config_directory.to_owned(),
            source,
        }
    })?;
    let without_extra_separators: PathBuf = absolute_path.components().collect();
    Ok(Fingerprint::of(without_extra_separators.as_os_str().as_bytes()).to_string())
}

fn path_written_in(content: Vec<u8>) -> Option<PathBuf> {
    let path = content.strip_suffix(b"\n")?.to_vec();
    Some(PathBuf::from(OsString::from_vec(path))).filter(|path| path.is_absolute())
}
