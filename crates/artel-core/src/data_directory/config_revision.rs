use std::collections::{BTreeMap, BTreeSet};

use super::{DataDirectory, DataDirectoryError, FoundFiles};

const COMMIT_MESSAGE: &str = "Record configuration changes";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigRevision {
    commit: String,
}

impl ConfigRevision {
    pub fn last_in(data_directory: &DataDirectory) -> Result<Option<Self>, DataDirectoryError> {
        let last_commit = data_directory.repository().last_commit()?;
        Ok(last_commit.map(|commit| Self { commit }))
    }

    pub(super) fn recorded_as(commit: &str) -> Self {
        Self {
            commit: commit.to_owned(),
        }
    }

    pub(super) fn of(
        FoundFiles { files }: &FoundFiles,
        data_directory: &DataDirectory,
    ) -> Result<Self, DataDirectoryError> {
        let repository = data_directory.repository();
        let last_commit = repository.last_commit()?;
        let files_of_the_last_commit = match &last_commit {
            Some(last_commit) => repository.files_still_kept_in(last_commit)?,
            None => Some(BTreeMap::new()),
        };
        let history_is_lost = files_of_the_last_commit.is_none();
        let committed_files = files_of_the_last_commit.unwrap_or_default();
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
            let file_to_commit = file.to_commit(
                |content| object_with(path, content),
                |sha256| repository.object_with_the_file(path, sha256),
            )?;
            if let Some(file_to_commit) = file_to_commit {
                files_to_commit.insert(path.clone(), file_to_commit);
            }
        }
        let commit = match last_commit {
            _ if history_is_lost => {
                repository.commit_that_begins_a_history(&files_to_commit, COMMIT_MESSAGE)?
            }
            Some(last_commit) if files_to_commit == committed_files => last_commit,
            _ => repository.commit(&files_to_commit, COMMIT_MESSAGE)?,
        };
        Ok(Self { commit })
    }

    pub fn commit(&self) -> &str {
        &self.commit
    }
}
