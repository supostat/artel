mod affected_projects;
mod file_change;
mod file_put_back;
mod line_difference;
mod place_of_the_file;
mod shown_difference;
mod shown_line;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use file_change::FileChange;
use file_put_back::FilePutBack;
use place_of_the_file::PlaceOfTheFile;
use shown_line::ShownLine;

pub use affected_projects::AffectedProjects;
pub use shown_difference::ShownDifference;

use crate::data_directory::{
    AcceptedFiles, CommittedFile, ConfigRevision, DataDirectory, DataDirectoryError,
    DataRepository, FoundFile, FoundFiles,
};
use crate::fingerprint::Fingerprint;
use crate::settings::SharedConfig;

const REJECTED_CHANGES: &str = "refs/artel/rejected";

type FilesOfASnapshot = BTreeMap<PathBuf, CommittedFile>;

#[derive(Debug, Clone)]
pub struct UnacceptedFiles {
    changes: Vec<FileChange>,
    found_shared_config: SharedConfig,
    found_files: FoundFiles,
}

impl PartialEq for UnacceptedFiles {
    fn eq(&self, other: &Self) -> bool {
        self.changes == other.changes
    }
}

impl UnacceptedFiles {
    pub fn found_beside(
        accepted_shared_config: &SharedConfig,
        accepted_files: &AcceptedFiles,
    ) -> Result<Option<Self>, DataDirectoryError> {
        let found_shared_config = accepted_shared_config.found_on_the_disk();
        let found_files = accepted_files.found_on_the_disk()?;
        let change_of_the_shared_config =
            (found_shared_config != *accepted_shared_config).then(|| FileChange {
                place: PlaceOfTheFile::SharedConfig {
                    file: accepted_shared_config.file().to_owned(),
                },
                accepted: accepted_shared_config.found().cloned(),
                found: found_shared_config.found().cloned(),
            });
        let changes_in_the_data_directory = accepted_files
            .paths_changed_in(&found_files)
            .into_iter()
            .map(|path| FileChange {
                place: PlaceOfTheFile::InTheDataDirectory {
                    path: path.to_owned(),
                },
                accepted: accepted_files.file_at(path).cloned(),
                found: found_files.file_at(path).cloned(),
            });
        let changes: Vec<FileChange> = change_of_the_shared_config
            .into_iter()
            .chain(changes_in_the_data_directory)
            .collect();
        let waits_for_an_answer = !changes.is_empty() || accepted_files.are_lost();
        Ok(waits_for_an_answer.then_some(Self {
            changes,
            found_shared_config,
            found_files,
        }))
    }

    pub fn item(&self) -> u64 {
        let described: String = self
            .changes
            .iter()
            .map(|change| format!("{}\n", change.fingerprint()))
            .collect();
        Fingerprint::of(described.as_bytes()).exact_in_every_json_reader()
    }

    pub fn names(&self) -> Vec<String> {
        self.changes.iter().map(FileChange::name).collect()
    }

    pub fn change_the_shared_config(&self) -> bool {
        self.changes
            .iter()
            .any(|change| matches!(change.place, PlaceOfTheFile::SharedConfig { .. }))
    }

    pub fn affected_projects(&self) -> AffectedProjects {
        self.changes
            .iter()
            .map(|change| change.place.only_project().map(str::to_owned))
            .collect::<Option<BTreeSet<String>>>()
            .map_or(AffectedProjects::Every, AffectedProjects::Only)
    }

    pub fn summaries(&self) -> Vec<String> {
        self.changes.iter().map(FileChange::summary).collect()
    }

    pub fn difference(&self, longest: usize) -> ShownDifference {
        let mut shown = ShownDifference::default();
        for change in &self.changes {
            if change.has_a_file_too_large_to_compare() {
                shown.leaves_out_a_large_file = true;
                continue;
            }
            let difference = change.difference();
            if difference.is_empty() {
                continue;
            }
            let room = longest.saturating_sub(shown.lines.len());
            let name = ShownLine {
                text: change.name(),
                is_cut: false,
            };
            shown.lines_left_out += (difference.len() + 1).saturating_sub(room);
            for line in std::iter::once(name)
                .chain(difference.iter().map(ShownLine::of))
                .take(room)
            {
                shown.has_a_cut_line |= line.is_cut;
                shown.lines.push(line.text);
            }
        }
        shown
    }

    pub fn trees_to_compare(
        &self,
        accepted_files: &AcceptedFiles,
    ) -> Result<[String; 2], DataDirectoryError> {
        let repository = accepted_files.data_directory().repository();
        let [accepted, found] = self.snapshots(accepted_files, &repository)?;
        Ok([repository.tree_of(&accepted)?, repository.tree_of(&found)?])
    }

    pub fn save_as_rejected(
        &self,
        accepted_files: &AcceptedFiles,
    ) -> Result<String, DataDirectoryError> {
        let repository = accepted_files.data_directory().repository();
        let [accepted_tree, found_tree] = self.trees_to_compare(accepted_files)?;
        let accepted_commit = repository.commit_of_the_tree(
            &accepted_tree,
            accepted_files.revision().map(ConfigRevision::commit),
            "Record the accepted files before a rejected change",
        )?;
        let rejected_commit = repository.commit_of_the_tree(
            &found_tree,
            Some(&accepted_commit),
            "Rejected change",
        )?;
        let reference = format!("{REJECTED_CHANGES}/{}", self.item());
        repository.point_the_reference(&reference, &rejected_commit)?;
        Ok(reference)
    }

    pub fn refuse_what_cannot_be_put_back(
        &self,
        data_directory: &DataDirectory,
    ) -> Result<(), DataDirectoryError> {
        for change in &self.changes {
            let path = change.place.on_the_disk(data_directory);
            if matches!(change.accepted, Some(FoundFile::NotOpened { .. })) {
                return Err(DataDirectoryError::NothingToPutBack { path });
            }
            let is_closed = matches!(change.found, Some(FoundFile::NotOpened { .. }));
            if is_closed && fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_dir()) {
                return Err(DataDirectoryError::ClosedDirectory { path });
            }
        }
        Ok(())
    }

    pub fn put_the_accepted_back(
        &self,
        accepted_files: &AcceptedFiles,
    ) -> Result<(), DataDirectoryError> {
        let data_directory = accepted_files.data_directory();
        for change in &self.changes {
            if change.accepted.is_none() {
                let path = change.place.on_the_disk(data_directory);
                FilePutBack::at(path.clone())
                    .take_away()
                    .map_err(DataDirectoryError::io(&path))?;
            }
        }
        for change in &self.changes {
            if let Some(accepted) = &change.accepted {
                let path = change.place.on_the_disk(data_directory);
                put_back(
                    accepted,
                    change.place.in_a_snapshot(),
                    &path,
                    accepted_files,
                )?;
            }
        }
        Ok(())
    }

    pub fn into_found(self) -> (SharedConfig, FoundFiles) {
        (self.found_shared_config, self.found_files)
    }

    fn snapshots(
        &self,
        accepted_files: &AcceptedFiles,
        repository: &DataRepository<'_>,
    ) -> Result<[FilesOfASnapshot; 2], DataDirectoryError> {
        let data_directory = accepted_files.data_directory();
        let mut accepted = accepted_files.committed()?;
        let mut found = accepted.clone();
        for change in &self.changes {
            let place = change.place.in_a_snapshot();
            let path = change.place.on_the_disk(data_directory);
            if let PlaceOfTheFile::SharedConfig { .. } = change.place
                && let Some(file) = committed(change.accepted.as_ref(), &path, repository)?
            {
                accepted.insert(place.to_owned(), file);
            }
            match committed(change.found.as_ref(), &path, repository)? {
                Some(file) => found.insert(place.to_owned(), file),
                None => found.remove(place),
            };
        }
        Ok([accepted, found])
    }
}

fn committed(
    file: Option<&FoundFile>,
    path: &Path,
    repository: &DataRepository<'_>,
) -> Result<Option<CommittedFile>, DataDirectoryError> {
    match file {
        Some(file) => file.to_commit(
            |content| repository.object_with(content),
            |sha256| repository.object_with_the_file(path, sha256),
        ),
        None => Ok(None),
    }
}

fn put_back(
    accepted: &FoundFile,
    path_in_the_revision: &Path,
    path: &Path,
    accepted_files: &AcceptedFiles,
) -> Result<(), DataDirectoryError> {
    let place = FilePutBack::at(path.to_owned());
    match accepted {
        FoundFile::Read {
            content,
            executable,
        } => place.with_content(content, *executable),
        FoundFile::TooLarge { sha256, executable } => {
            let content = kept_content(accepted_files, path_in_the_revision)?
                .filter(|content| Fingerprint::of(content).to_string() == *sha256)
                .ok_or_else(|| DataDirectoryError::KeptContentIsForeign {
                    path: path.to_owned(),
                })?;
            place.with_content(&content, *executable)
        }
        FoundFile::Link { target } => place.with_a_link_to(target),
        FoundFile::NotOpened { .. } => {
            return Err(DataDirectoryError::NothingToPutBack {
                path: path.to_owned(),
            });
        }
    }
    .map_err(DataDirectoryError::io(path))
}

fn kept_content(
    accepted_files: &AcceptedFiles,
    path_in_the_revision: &Path,
) -> Result<Option<Vec<u8>>, DataDirectoryError> {
    let files = accepted_files.committed()?;
    let Some(file) = files.get(path_in_the_revision) else {
        return Ok(None);
    };
    Ok(accepted_files
        .data_directory()
        .repository()
        .contents_of(&BTreeSet::from([file.object.as_str()]))?
        .remove(&file.object))
}
