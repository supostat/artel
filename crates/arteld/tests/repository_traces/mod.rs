use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::daemon_stage::git;

const DIRECTORY_OF_GIT: &str = ".git";
const FILES_OF_GIT: [&str; 4] = ["config", "HEAD", "index", "info/exclude"];

#[derive(Debug, PartialEq)]
pub struct RepositoryTraces {
    files: BTreeMap<PathBuf, Vec<u8>>,
    files_of_git: Vec<Vec<u8>>,
    references: String,
    worktrees: String,
    has_records_of_worktrees: bool,
    status: String,
}

impl RepositoryTraces {
    pub fn of(repository: &Path) -> Self {
        let git_directory = repository.join(DIRECTORY_OF_GIT);
        let status = git(repository, &["status", "--porcelain"]);
        Self {
            files: files_below(repository),
            files_of_git: FILES_OF_GIT
                .iter()
                .map(|file| fs::read(git_directory.join(file)).unwrap())
                .collect(),
            references: git(repository, &["for-each-ref"]),
            worktrees: git(repository, &["worktree", "list", "--porcelain"]),
            has_records_of_worktrees: git_directory.join("worktrees").exists(),
            status,
        }
    }
}

fn files_below(directory: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.ends_with(DIRECTORY_OF_GIT) {
            continue;
        }
        if path.is_dir() {
            files.extend(files_below(&path));
        } else {
            let contents = fs::read(&path).unwrap();
            files.insert(path, contents);
        }
    }
    files
}
