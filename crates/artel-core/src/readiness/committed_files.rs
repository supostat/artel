use std::collections::{BTreeMap, BTreeSet};

use super::INSTRUCTION_FILES;

pub(super) const MAKEFILES_IN_SEARCH_ORDER: [&str; 3] = ["GNUmakefile", "makefile", "Makefile"];
pub(super) const JUSTFILES_IN_SEARCH_ORDER: [&str; 3] = ["justfile", "Justfile", ".justfile"];
pub(super) const PACKAGE_FILE: &str = "package.json";
pub(super) const YARN_LOCK: &str = "yarn.lock";
pub(super) const CARGO_FILE: &str = "Cargo.toml";
pub(super) const GEMFILE: &str = "Gemfile";
pub(super) const GEMFILE_LOCK: &str = "Gemfile.lock";
pub(super) const COMPOSE_FILES_IN_SEARCH_ORDER: [&str; 4] = [
    "compose.yaml",
    "compose.yml",
    "docker-compose.yaml",
    "docker-compose.yml",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommittedFiles {
    paths: BTreeSet<String>,
    texts: BTreeMap<String, String>,
}

impl CommittedFiles {
    pub fn read<Failure>(
        paths: BTreeSet<String>,
        mut text_of: impl FnMut(&str) -> Result<Option<String>, Failure>,
    ) -> Result<Self, Failure> {
        let mut texts = BTreeMap::new();
        for path in paths_to_read().filter(|path| paths.contains(*path)) {
            if let Some(text) = text_of(path)? {
                texts.insert(path.to_owned(), text);
            }
        }
        Ok(Self { paths, texts })
    }

    pub fn contains(&self, path: &str) -> bool {
        self.paths.contains(path)
    }

    pub fn text_of(&self, path: &str) -> Option<&str> {
        self.texts.get(path).map(String::as_str)
    }

    pub fn has_a_compose_file(&self) -> bool {
        COMPOSE_FILES_IN_SEARCH_ORDER
            .iter()
            .any(|file| self.contains(file))
    }

    pub(super) fn paths(&self) -> impl Iterator<Item = &str> {
        self.paths.iter().map(String::as_str)
    }

    pub(super) fn has_files_below(&self, directory: &str) -> bool {
        self.paths.iter().any(|path| {
            path.strip_prefix(directory)
                .is_some_and(|path_below| path_below.starts_with('/'))
        })
    }

    pub(super) fn first_text_of(&self, files: &[&str]) -> Option<&str> {
        files.iter().find_map(|file| self.text_of(file))
    }

    pub(super) fn build_files_in_subdirectories(&self) -> Vec<String> {
        self.paths
            .iter()
            .filter(|path| {
                path.rsplit_once('/')
                    .is_some_and(|(_, name)| build_files().any(|build_file| build_file == name))
            })
            .cloned()
            .collect()
    }
}

fn build_files() -> impl Iterator<Item = &'static str> {
    MAKEFILES_IN_SEARCH_ORDER
        .into_iter()
        .chain(JUSTFILES_IN_SEARCH_ORDER)
        .chain([PACKAGE_FILE, CARGO_FILE, GEMFILE])
}

fn paths_to_read() -> impl Iterator<Item = &'static str> {
    build_files()
        .chain([YARN_LOCK, GEMFILE_LOCK])
        .chain(COMPOSE_FILES_IN_SEARCH_ORDER)
        .chain(INSTRUCTION_FILES)
}
