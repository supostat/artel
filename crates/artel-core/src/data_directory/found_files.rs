use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use super::composed_path::composed;
use super::{
    CommittedFile, DataDirectory, DataDirectoryError, DataRepository, FILE_WITH_GIT_RULES,
    FoundFile, IGNORED_BY_GIT, never_holds_accepted_files,
};
use crate::fingerprint::Fingerprint;

const GIT_RULES_OUTSIDE_THE_FILES: &str = ".git/info/exclude";
const END_OF_A_NAME_OR_A_DESCRIPTION: u8 = 0;

#[derive(Debug, Clone)]
pub struct FoundFiles {
    pub(super) files: BTreeMap<PathBuf, FoundFile>,
}

#[derive(Default)]
struct ListedPaths {
    files: BTreeSet<PathBuf>,
    directories_not_opened: BTreeMap<PathBuf, FoundFile>,
}

impl FoundFiles {
    pub(crate) fn file_at(&self, path_in_the_data_directory: &Path) -> Option<&FoundFile> {
        self.files.get(path_in_the_data_directory)
    }

    pub fn are_only_what_arteld_wrote_itself(&self) -> bool {
        let written_by_arteld = FoundFile::with_content(IGNORED_BY_GIT.into(), false);
        self.files == BTreeMap::from([(PathBuf::from(FILE_WITH_GIT_RULES), written_by_arteld)])
    }

    pub(super) fn sha256(&self) -> String {
        sha256_of(&self.files)
    }

    pub(super) fn kept_in(
        repository: &DataRepository<'_>,
        committed_files: BTreeMap<PathBuf, CommittedFile>,
    ) -> Result<Self, DataDirectoryError> {
        let objects: BTreeSet<&str> = committed_files
            .values()
            .map(|committed_file| committed_file.object.as_str())
            .collect();
        let large_objects = repository.objects_too_large_to_read(&objects)?;
        let small_objects = objects
            .into_iter()
            .filter(|object| !large_objects.contains(*object))
            .collect();
        let small_contents = repository.contents_of(&small_objects)?;
        let mut files = BTreeMap::new();
        for (path, committed_file) in committed_files {
            let object = &committed_file.object;
            let content = if large_objects.contains(object) {
                repository
                    .contents_of(&BTreeSet::from([object.as_str()]))?
                    .remove(object)
            } else {
                small_contents.get(object).cloned()
            };
            let Some(content) = content else {
                return Err(DataDirectoryError::KeptContentIsMissing { path });
            };
            files.insert(path, committed_file.found_with(content));
        }
        Ok(Self { files })
    }

    pub(super) fn on_the_disk(
        data_directory: &DataDirectory,
        is_known: impl Fn(&Path) -> bool,
    ) -> Result<Self, DataDirectoryError> {
        let root = data_directory.root();
        let ListedPaths {
            files: mut paths,
            mut directories_not_opened,
        } = ListedPaths::beneath(root)?;
        let new_paths: Vec<&Path> = paths
            .iter()
            .chain(directories_not_opened.keys())
            .map(PathBuf::as_path)
            .filter(|path| !is_known(path))
            .collect();
        if !new_paths.is_empty() && git_can_read_its_rules(root, &paths) {
            for excluded in data_directory.repository().excluded_among(&new_paths)? {
                paths.remove(&excluded);
                directories_not_opened.remove(&excluded);
            }
        }
        let mut files = directories_not_opened;
        for path in paths {
            if let Some(file) = FoundFile::at(&root.join(&path)) {
                files.insert(path, file);
            }
        }
        Ok(Self { files })
    }
}

impl ListedPaths {
    fn beneath(root: &Path) -> Result<Self, DataDirectoryError> {
        let mut listed = Self::default();
        let mut unlisted_directories = vec![PathBuf::new()];
        while let Some(directory) = unlisted_directories.pop() {
            let entries = match fs::read_dir(root.join(&directory)) {
                Ok(entries) => entries,
                Err(source) if directory == Path::new("") => {
                    return Err(DataDirectoryError::io(root)(source));
                }
                Err(source) if source.kind() == io::ErrorKind::NotFound => continue,
                Err(source) => {
                    listed
                        .directories_not_opened
                        .insert(directory, FoundFile::not_opened(&source));
                    continue;
                }
            };
            for entry in entries {
                let entry = entry.map_err(DataDirectoryError::io(root))?;
                let path = composed(&directory.join(entry.file_name()));
                if never_holds_accepted_files(&path) {
                    continue;
                }
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    unlisted_directories.push(path);
                } else {
                    listed.files.insert(path);
                }
            }
        }
        Ok(listed)
    }
}

pub(super) fn sha256_of(files: &BTreeMap<PathBuf, FoundFile>) -> String {
    let mut described = Vec::new();
    for (path, file) in files {
        if matches!(file, FoundFile::NotOpened { .. }) {
            continue;
        }
        described.extend_from_slice(path.as_os_str().as_bytes());
        described.push(END_OF_A_NAME_OR_A_DESCRIPTION);
        described.extend(file.description());
        described.push(END_OF_A_NAME_OR_A_DESCRIPTION);
    }
    Fingerprint::of(&described).to_string()
}

fn git_can_read_its_rules(root: &Path, listed_files: &BTreeSet<PathBuf>) -> bool {
    listed_files
        .iter()
        .map(PathBuf::as_path)
        .filter(|path| path.ends_with(FILE_WITH_GIT_RULES))
        .chain([Path::new(GIT_RULES_OUTSIDE_THE_FILES)])
        .all(|path| {
            !matches!(
                FoundFile::at(&root.join(path)),
                Some(FoundFile::NotOpened { .. })
            )
        })
}
