use super::CommittedFiles;
use super::committed_files::{
    COMPOSE_FILES_IN_SEARCH_ORDER, JUSTFILES_IN_SEARCH_ORDER, MAKEFILES_IN_SEARCH_ORDER,
    PACKAGE_FILE,
};

const TEST_DIRECTORIES: [&str; 4] = ["tests", "test", "spec", "__tests__"];
const MARKS_OF_A_TEST_FILE: [&str; 2] = [".test.", ".spec."];
const DIRECTORIES_OF_THE_CI: [&str; 2] = [".github/workflows", ".circleci"];
const FILE_OF_THE_CI: &str = ".gitlab-ci.yml";

pub(super) fn files_worth_protecting(files: &CommittedFiles) -> Vec<String> {
    let test_directories = TEST_DIRECTORIES
        .into_iter()
        .filter_map(|directory| pattern_of_a_test_directory(files, directory));
    let test_files = MARKS_OF_A_TEST_FILE
        .into_iter()
        .filter(|mark| files.paths().any(|path| is_beside_the_code(path, mark)))
        .map(|mark| format!("**/*{mark}*"));
    let files_with_commands = MAKEFILES_IN_SEARCH_ORDER
        .into_iter()
        .chain(JUSTFILES_IN_SEARCH_ORDER)
        .chain([PACKAGE_FILE, FILE_OF_THE_CI])
        .chain(COMPOSE_FILES_IN_SEARCH_ORDER)
        .filter(|file| files.contains(file))
        .map(str::to_owned);
    let directories_of_the_ci = DIRECTORIES_OF_THE_CI
        .into_iter()
        .filter(|directory| files.has_files_below(directory))
        .map(|directory| format!("{directory}/**"));
    test_directories
        .chain(test_files)
        .chain(files_with_commands)
        .chain(directories_of_the_ci)
        .collect()
}

fn pattern_of_a_test_directory(files: &CommittedFiles, directory: &str) -> Option<String> {
    let depths: Vec<usize> = files
        .paths()
        .filter_map(|path| directories_of(path).position(|component| component == directory))
        .collect();
    if depths.is_empty() {
        None
    } else if depths.iter().all(|depth| *depth == 0) {
        Some(format!("{directory}/**"))
    } else {
        Some(format!("**/{directory}/**"))
    }
}

fn is_beside_the_code(path: &str, mark_of_a_test_file: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.contains(mark_of_a_test_file)
        && !directories_of(path).any(|component| TEST_DIRECTORIES.contains(&component))
}

fn directories_of(path: &str) -> impl Iterator<Item = &str> {
    path.rsplit_once('/')
        .into_iter()
        .flat_map(|(directories, _)| directories.split('/'))
}
