use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;

use super::mentions::Mentions;
use super::tool_leftovers::{is_a_directory_of_a_tool, is_a_file_of_a_tool};
use super::{CheckedCommit, CopyError, NeedOfAFile, NeededFile};

const ENDINGS_OF_SAMPLES: [&str; 4] = ["example", "sample", "template", "dist"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilesOutsideGit {
    needed: Vec<NeededFile>,
    others: Vec<String>,
    places_of_the_others: Vec<String>,
}

impl FilesOutsideGit {
    pub(crate) fn around(commit: &CheckedCommit) -> Result<Self, CopyError> {
        let places = places_outside_git(commit)?;
        let mut paths = BTreeSet::new();
        for place in &places {
            if place.ends_with('/') {
                collect_files_below(commit.repository(), place, &mut paths)?;
            } else {
                paths.insert(place.clone());
            }
        }
        paths.retain(|path| !commit.files().contains(path));

        let names_in_git: BTreeSet<&str> =
            commit.files().iter().map(|path| name_of(path)).collect();
        let lies_beside_files_in_git = |path: &str| places.iter().any(|place| place == path);
        let paths_without_a_sample = paths
            .iter()
            .filter(|path| !path.ends_with('/') && sample_of(path, commit).is_none())
            .map(String::as_str)
            .collect();
        let mut mentions = Mentions::of(paths_without_a_sample, |path| {
            let name = name_of(path);
            lies_beside_files_in_git(path)
                && !reads_like_a_word(name)
                && !names_in_git.contains(name)
        });
        commit.find(&mut mentions)?;

        let mut needed = Vec::new();
        let mut others = Vec::new();
        for path in &paths {
            let sample = sample_of(path, commit).map(|sample| NeedOfAFile::SampleInGit { sample });
            let need = sample.or_else(|| {
                let file = mentions.first_file_with(path)?;
                Some(NeedOfAFile::MentionedIn { file: file.clone() })
            });
            match need {
                Some(need) => needed.push(NeededFile {
                    path: path.clone(),
                    need,
                }),
                None => others.push(path.clone()),
            }
        }
        let places_of_the_others = places
            .into_iter()
            .filter(|place| others.iter().any(|path| lies_in(path, place)))
            .collect();
        Ok(Self {
            needed,
            others,
            places_of_the_others,
        })
    }

    pub fn needed(&self) -> &[NeededFile] {
        &self.needed
    }

    pub fn others(&self) -> &[String] {
        &self.others
    }

    pub fn places_of_the_others(&self) -> &[String] {
        &self.places_of_the_others
    }
}

fn places_outside_git(commit: &CheckedCommit) -> Result<Vec<String>, CopyError> {
    let mut listed = BTreeSet::new();
    for files_git_ignores in [None, Some("--ignored")] {
        let mut arguments = vec![
            "ls-files",
            "-z",
            "--others",
            "--exclude-standard",
            "--directory",
        ];
        arguments.extend(files_git_ignores);
        listed.extend(
            commit
                .git()
                .output_of(&arguments)?
                .split_terminator('\0')
                .map(str::to_owned),
        );
    }
    let mut places: Vec<String> = Vec::new();
    for place in listed {
        let is_inside_the_previous_one = places
            .last()
            .is_some_and(|previous| lies_in(&place, previous));
        if !is_inside_the_previous_one {
            places.push(place);
        }
    }
    places.retain(|place| !is_left_by_a_tool(place));
    Ok(places)
}

fn collect_files_below(
    repository: &Path,
    directory: &str,
    paths: &mut BTreeSet<String>,
) -> Result<(), CopyError> {
    let directory_on_the_disk = repository.join(directory);
    let is_a_repository_of_its_own = directory_on_the_disk
        .join(".git")
        .try_exists()
        .unwrap_or(false);
    if is_a_repository_of_its_own {
        paths.insert(directory.to_owned());
        return Ok(());
    }
    let entries = match fs::read_dir(&directory_on_the_disk) {
        Ok(entries) => entries,
        Err(source) if source.kind() == io::ErrorKind::PermissionDenied => {
            paths.insert(directory.to_owned());
            return Ok(());
        }
        Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(source) => return Err(CopyError::io(&directory_on_the_disk)(source)),
    };
    for entry in entries {
        let entry = entry.map_err(CopyError::io(&directory_on_the_disk))?;
        let is_a_directory = entry
            .file_type()
            .map_err(CopyError::io(&entry.path()))?
            .is_dir();
        let ending = if is_a_directory { "/" } else { "" };
        let path = format!("{directory}{}{ending}", entry.file_name().to_string_lossy());
        if is_left_by_a_tool(&path) {
            continue;
        }
        if is_a_directory {
            collect_files_below(repository, &path, paths)?;
        } else {
            paths.insert(path);
        }
    }
    Ok(())
}

fn is_left_by_a_tool(path: &str) -> bool {
    if path.ends_with('/') {
        is_a_directory_of_a_tool(name_of(path))
    } else {
        is_a_file_of_a_tool(name_of(path))
    }
}

fn sample_of(path: &str, commit: &CheckedCommit) -> Option<String> {
    ENDINGS_OF_SAMPLES
        .iter()
        .flat_map(|ending| {
            let sample_with_its_own_ending = format!("{path}.{ending}");
            let sample_with_the_ending_of_the_file = Path::new(name_of(path))
                .extension()
                .and_then(|extension| extension.to_str())
                .and_then(|extension| {
                    let path_without_the_extension = path.strip_suffix(extension)?;
                    Some(format!("{path_without_the_extension}{ending}.{extension}"))
                });
            [
                Some(sample_with_its_own_ending),
                sample_with_the_ending_of_the_file,
            ]
        })
        .flatten()
        .find(|sample| commit.files().contains(sample))
}

fn lies_in(path: &str, place: &str) -> bool {
    path == place || (place.ends_with('/') && path.starts_with(place))
}

pub(crate) fn name_of(path: &str) -> &str {
    let path = path.trim_end_matches('/');
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

fn reads_like_a_word(name: &str) -> bool {
    !name.contains('.')
}
