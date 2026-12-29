use std::collections::{BTreeMap, BTreeSet};

use super::committed_file::CommittedFile;
use super::{DataDirectory, DataDirectoryError, FoundFile, FoundFiles};

const COMMIT_MESSAGE: &str = "Record configuration changes";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigRevision {
    commit: String,
}

impl ConfigRevision {
    pub(super) fn of(
        FoundFiles { files }: &FoundFiles,
        data_directory: &DataDirectory,
    ) -> Result<Self, DataDirectoryError> {
        let repository = data_directory.repository();
        let last_commit = repository.last_commit()?;
        let committed_files = match &last_commit {
            Some(last_commit) => repository.files_of(last_commit)?,
            None => BTreeMap::new(),
        };
        let committed_objects: BTreeSet<&str> = files
            .iter()
            .filter(|(_, file)| file.content_kept_in_memory().is_some())
            .filter_map(|(path, _)| Some(committed_files.get(path)?.object.as_str()))
            .collect();
        let committed_contents = repository.contents_of(&committed_objects)?;
        let object_with = |path, content: &[u8]| {
            let committed_object = committed_files
                .get(path)
                .map(|committed_file| &committed_file.object)
                .filter(|object| {
                    committed_contents.get(*object).map(Vec::as_slice) == Some(content)
                });
            match committed_object {
                Some(object) => Ok(object.clone()),
                None => repository.object_with(content),
            }
        };
        let mut files_to_commit = BTreeMap::new();
        for (path, file) in files {
            let file_to_commit = match file {
                FoundFile::Read {
                    content,
                    executable,
                } => CommittedFile::file(object_with(path, content)?, *executable),
                FoundFile::TooLarge { sha256, executable } => {
                    CommittedFile::file(repository.object_with_the_file(path, sha256)?, *executable)
                }
                FoundFile::Link { target } => {
                    CommittedFile::link(object_with(path, target.as_os_str().as_encoded_bytes())?)
                }
                FoundFile::NotOpened { .. } => continue,
            };
            files_to_commit.insert(path.clone(), file_to_commit);
        }
        let commit = match last_commit {
            Some(last_commit) if files_to_commit == committed_files => last_commit,
            _ => repository.commit(&files_to_commit, COMMIT_MESSAGE)?,
        };
        Ok(Self { commit })
    }

    pub fn commit(&self) -> &str {
        &self.commit
    }
}
