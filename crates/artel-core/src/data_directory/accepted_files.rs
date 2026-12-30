use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use super::composed_path::composed;
use super::found_files::sha256_of;
use super::{
    CommittedFile, ConfigRevision, DataDirectory, DataDirectoryError, FoundFile, FoundFiles,
};

const NOT_RECORDED: &str = "arteld has no record of the settings you accepted";

#[derive(Debug, Clone)]
pub struct AcceptedFiles {
    data_directory: DataDirectory,
    files: BTreeMap<PathBuf, FoundFile>,
    revision: Option<ConfigRevision>,
    loss: Option<String>,
}

impl AcceptedFiles {
    pub fn taken_from_the_disk(data_directory: &DataDirectory) -> Result<Self, DataDirectoryError> {
        let repository = data_directory.repository();
        let committed_files = match repository.last_commit()? {
            Some(last_commit) => repository.files_of(&last_commit)?,
            None => BTreeMap::new(),
        };
        let found_files =
            FoundFiles::on_the_disk(data_directory, |path| committed_files.contains_key(path))?;
        Self::holding(found_files, data_directory)
    }

    pub fn recorded_as(
        data_directory: &DataDirectory,
        revision: &str,
        sha256: &str,
    ) -> Result<Self, DataDirectoryError> {
        let repository = data_directory.repository();
        let committed_files = repository.files_of(revision);
        let found_files = FoundFiles::on_the_disk(data_directory, |path| {
            committed_files
                .as_ref()
                .is_ok_and(|files| files.contains_key(path))
        })?;
        if found_files.sha256() == sha256 {
            return Self::holding(found_files, data_directory);
        }
        let kept_files = committed_files
            .and_then(|files| FoundFiles::kept_in(&repository, files))
            .map_err(|source| DataDirectoryError::AcceptedFilesAreLost {
                revision: revision.to_owned(),
                source: Box::new(source),
            })?;
        if kept_files.sha256() != sha256 {
            return Err(DataDirectoryError::KeptFilesAreForeign {
                revision: revision.to_owned(),
            });
        }
        Ok(Self {
            data_directory: data_directory.clone(),
            files: kept_files.files,
            revision: Some(ConfigRevision::recorded_as(revision)),
            loss: None,
        })
    }

    pub fn lost(data_directory: &DataDirectory, revision: &str, reason: String) -> Self {
        Self {
            data_directory: data_directory.clone(),
            files: BTreeMap::new(),
            revision: Some(ConfigRevision::recorded_as(revision)),
            loss: Some(reason),
        }
    }

    pub fn not_recorded(data_directory: &DataDirectory) -> Self {
        Self {
            data_directory: data_directory.clone(),
            files: BTreeMap::new(),
            revision: None,
            loss: Some(NOT_RECORDED.to_owned()),
        }
    }

    pub(crate) fn are_lost(&self) -> bool {
        self.loss.is_some()
    }

    fn holding(
        found_files: FoundFiles,
        data_directory: &DataDirectory,
    ) -> Result<Self, DataDirectoryError> {
        Ok(Self {
            data_directory: data_directory.clone(),
            revision: Some(ConfigRevision::of(&found_files, data_directory)?),
            files: found_files.files,
            loss: None,
        })
    }

    pub fn found_on_the_disk(&self) -> Result<FoundFiles, DataDirectoryError> {
        FoundFiles::on_the_disk(&self.data_directory, |path| self.files.contains_key(path))
    }

    pub fn paths_changed_in<'files>(
        &'files self,
        found_files: &'files FoundFiles,
    ) -> Vec<&'files Path> {
        let changed_or_added = found_files
            .files
            .iter()
            .filter(|(path, file)| self.files.get(*path) != Some(file))
            .map(|(path, _)| path.as_path());
        let removed = self
            .files
            .keys()
            .filter(|path| !found_files.files.contains_key(*path))
            .map(PathBuf::as_path);
        let mut changed_paths: Vec<&Path> = changed_or_added.chain(removed).collect();
        changed_paths.sort();
        changed_paths
    }

    pub(crate) fn file_at(&self, path_in_the_data_directory: &Path) -> Option<&FoundFile> {
        self.files.get(path_in_the_data_directory)
    }

    pub fn accept(&mut self, found_files: FoundFiles) -> Result<(), DataDirectoryError> {
        *self = Self::holding(found_files, &self.data_directory)?;
        Ok(())
    }

    pub fn sha256(&self) -> String {
        sha256_of(&self.files)
    }

    pub fn revision(&self) -> Option<&ConfigRevision> {
        self.revision.as_ref()
    }

    pub(crate) fn committed(&self) -> Result<BTreeMap<PathBuf, CommittedFile>, DataDirectoryError> {
        self.revision()
            .map(|revision| self.data_directory.repository().files_of(revision.commit()))
            .transpose()
            .map(Option::unwrap_or_default)
    }

    pub fn data_directory(&self) -> &DataDirectory {
        &self.data_directory
    }

    pub fn text_of(&self, file: &Path) -> io::Result<Option<&str>> {
        let path = self.path_in_the_data_directory(file)?;
        self.refuse_to_read_what_is_lost()?;
        self.refuse_an_obstacle_above(&path)?;
        self.files.get(&path).map(FoundFile::text).transpose()
    }

    pub fn names_in(&self, directory: &Path) -> io::Result<Vec<&str>> {
        let directory = self.path_in_the_data_directory(directory)?;
        self.refuse_to_read_what_is_lost()?;
        self.refuse_an_obstacle_above(&directory)?;
        if let Some(file) = self.files.get(&directory) {
            return Err(
                file.obstacle_to_the_files_beneath(&self.data_directory.root().join(directory))
            );
        }
        Ok(self
            .files
            .keys()
            .filter(|path| path.parent() == Some(&directory))
            .filter_map(|path| path.file_name()?.to_str())
            .collect())
    }

    fn path_in_the_data_directory(&self, path: &Path) -> io::Result<PathBuf> {
        path.strip_prefix(self.data_directory.root())
            .map(composed)
            .map_err(|_| {
                io::Error::other(format!(
                    "it is outside the data directory {}",
                    self.data_directory.root().display()
                ))
            })
    }

    fn refuse_to_read_what_is_lost(&self) -> io::Result<()> {
        match &self.loss {
            None => Ok(()),
            Some(reason) => Err(io::Error::other(reason.clone())),
        }
    }

    fn refuse_an_obstacle_above(&self, path: &Path) -> io::Result<()> {
        let obstacle = path
            .ancestors()
            .skip(1)
            .find_map(|directory| Some((directory, self.files.get(directory)?)));
        match obstacle {
            None => Ok(()),
            Some((directory, file)) => {
                Err(file.obstacle_to_the_files_beneath(&self.data_directory.root().join(directory)))
            }
        }
    }
}
