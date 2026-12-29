use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use super::composed_path::composed;
use super::{ConfigRevision, DataDirectory, DataDirectoryError, FoundFile, FoundFiles};

#[derive(Debug, Clone)]
pub struct AcceptedFiles {
    data_directory: DataDirectory,
    files: BTreeMap<PathBuf, FoundFile>,
    revision: ConfigRevision,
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
        Ok(Self {
            data_directory: data_directory.clone(),
            revision: ConfigRevision::of(&found_files, data_directory)?,
            files: found_files.files,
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
        self.revision = ConfigRevision::of(&found_files, &self.data_directory)?;
        self.files = found_files.files;
        Ok(())
    }

    pub fn revision(&self) -> &ConfigRevision {
        &self.revision
    }

    pub fn data_directory(&self) -> &DataDirectory {
        &self.data_directory
    }

    pub fn text_of(&self, file: &Path) -> io::Result<Option<&str>> {
        let path = self.path_in_the_data_directory(file)?;
        self.refuse_an_obstacle_above(&path)?;
        self.files.get(&path).map(FoundFile::text).transpose()
    }

    pub fn names_in(&self, directory: &Path) -> io::Result<Vec<&str>> {
        let directory = self.path_in_the_data_directory(directory)?;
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
