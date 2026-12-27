use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::files_outside_git::name_of;

pub(crate) struct Mentions<'sought> {
    paths: BTreeSet<&'sought str>,
    names_of_the_paths: BTreeSet<&'sought str>,
    paths_known_by_name: BTreeMap<&'sought str, Vec<&'sought str>>,
    first_file_with: BTreeMap<&'sought str, String>,
}

impl<'sought> Mentions<'sought> {
    pub(crate) fn of(paths: BTreeSet<&'sought str>, name_is_enough: impl Fn(&str) -> bool) -> Self {
        let mut paths_known_by_name: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for path in paths.iter().filter(|path| name_is_enough(path)) {
            paths_known_by_name
                .entry(name_of(path))
                .or_default()
                .push(path);
        }
        Self {
            names_of_the_paths: paths.iter().map(|path| name_of(path)).collect(),
            paths,
            paths_known_by_name,
            first_file_with: BTreeMap::new(),
        }
    }

    pub(crate) fn are_all_found(&self) -> bool {
        self.first_file_with.len() == self.paths.len()
    }

    pub(crate) fn first_file_with(&self, path: &str) -> Option<&String> {
        self.first_file_with.get(path)
    }

    pub(crate) fn look_at(&mut self, line: &str, file: &str) {
        for named_path in paths_in(line) {
            for name in &named_path {
                for path in self.paths_known_by_name.get(name).into_iter().flatten() {
                    self.first_file_with
                        .entry(path)
                        .or_insert_with(|| file.to_owned());
                }
            }
            for path in self.paths_meant_by(&named_path, file) {
                self.first_file_with
                    .entry(path)
                    .or_insert_with(|| file.to_owned());
            }
        }
    }

    fn paths_meant_by(&self, named_path: &[&str], file: &str) -> Vec<&'sought str> {
        let names_a_sought_file = named_path
            .last()
            .is_some_and(|name| self.names_of_the_paths.contains(name));
        if !names_a_sought_file {
            return Vec::new();
        }
        let directories_above_the_file: Vec<&Path> = Path::new(file).ancestors().skip(1).collect();
        (0..named_path.len().saturating_sub(1))
            .map(|start| named_path[start..].join("/"))
            .flat_map(|ending| {
                directories_above_the_file
                    .iter()
                    .map(move |directory| directory.join(&ending))
            })
            .filter_map(|path| self.paths.get(path.to_str()?).copied())
            .collect()
    }
}

fn paths_in(line: &str) -> impl Iterator<Item = Vec<&str>> {
    line.split(|character: char| {
        !character.is_alphanumeric() && !matches!(character, '.' | '_' | '-' | '/')
    })
    .map(|path| {
        path.split('/')
            .map(|name| name.trim_end_matches('.'))
            .filter(|name| !name.is_empty())
            .collect()
    })
}
