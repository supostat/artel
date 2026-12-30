use super::SharedConfig;
use crate::data_directory::{DataDirectory, DataDirectoryError};

const ACCEPTED_SHARED_CONFIG: &str = "refs/artel/shared-config";

pub struct KeptSharedConfig<'directory> {
    data_directory: &'directory DataDirectory,
}

impl<'directory> KeptSharedConfig<'directory> {
    pub fn in_the(data_directory: &'directory DataDirectory) -> Self {
        Self { data_directory }
    }

    pub fn keep(&self, accepted: &SharedConfig) -> Result<(), DataDirectoryError> {
        let Some(content) = accepted.content() else {
            return Ok(());
        };
        let repository = self.data_directory.repository();
        let object = repository.object_with(content)?;
        repository.point_the_reference(ACCEPTED_SHARED_CONFIG, &object)
    }

    pub fn recorded_as(
        &self,
        sha256: Option<&str>,
        on_the_disk: &SharedConfig,
    ) -> Result<SharedConfig, DataDirectoryError> {
        let Some(sha256) = sha256 else {
            return Ok(on_the_disk.before_it_appeared());
        };
        if on_the_disk.sha256().as_deref() == Some(sha256) {
            return Ok(on_the_disk.clone());
        }
        let file = on_the_disk.file();
        let kept = self
            .data_directory
            .repository()
            .content_behind(ACCEPTED_SHARED_CONFIG)
            .map(|content| on_the_disk.with_the_content(content))
            .map_err(|source| DataDirectoryError::AcceptedSharedConfigIsLost {
                file: file.to_owned(),
                source: Box::new(source),
            })?;
        if kept.sha256().as_deref() != Some(sha256) {
            return Err(DataDirectoryError::KeptContentIsForeign {
                path: file.to_owned(),
            });
        }
        Ok(kept)
    }
}
