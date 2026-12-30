use artel_core::daemon_record::AcceptedSettings;
use artel_core::data_directory::AcceptedFiles;
use artel_core::settings::SharedConfig;
use artel_proto::EventKind;
use jiff::Timestamp;

use crate::daemon_error::DaemonError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcceptedOnRecord {
    pub revision: String,
    pub files_sha256: String,
    pub shared_config_sha256: Option<String>,
}

impl AcceptedOnRecord {
    pub fn of(
        shared_config: &SharedConfig,
        accepted_files: &AcceptedFiles,
    ) -> Result<Self, DaemonError> {
        Ok(Self {
            revision: Self::revision_of(accepted_files)?,
            files_sha256: accepted_files.sha256(),
            shared_config_sha256: shared_config.sha256(),
        })
    }

    pub fn revision_of(accepted_files: &AcceptedFiles) -> Result<String, DaemonError> {
        accepted_files
            .revision()
            .map(|revision| revision.commit().to_owned())
            .ok_or(DaemonError::NothingIsAccepted)
    }

    pub fn told_by_the_mark(mark: AcceptedSettings) -> (Timestamp, Self) {
        let AcceptedSettings {
            accepted_at,
            revision,
            files_sha256,
            shared_config_sha256,
        } = mark;
        let accepted = Self {
            revision,
            files_sha256,
            shared_config_sha256,
        };
        (accepted_at, accepted)
    }

    pub fn marked_at(self, accepted_at: Timestamp) -> AcceptedSettings {
        AcceptedSettings {
            accepted_at,
            revision: self.revision,
            files_sha256: self.files_sha256,
            shared_config_sha256: self.shared_config_sha256,
        }
    }

    pub fn change_since(self, earlier: Option<&Self>) -> Option<EventKind> {
        if earlier == Some(&self) {
            return None;
        }
        let shared_config_changed =
            earlier.is_none_or(|earlier| earlier.shared_config_sha256 != self.shared_config_sha256);
        Some(EventKind::SettingsChanged {
            shared_config_sha256: self.shared_config_sha256.filter(|_| shared_config_changed),
            accepted_files_sha256: Some(self.files_sha256),
        })
    }
}
