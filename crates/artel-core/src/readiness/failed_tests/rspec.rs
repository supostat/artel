const START_OF_THE_LIST: &str = "Failed examples:";
const FAILED_EXAMPLE: &str = "rspec ";
const UNLOADED_FILE: &str = "An error occurred while loading ";

pub(super) fn failed_tests_in(output: &str) -> Vec<String> {
    let mut failed_tests = Vec::new();
    let mut is_in_the_list = false;
    for line in output.lines().filter(|line| !line.is_empty()) {
        if let Some(file) = line.strip_prefix(UNLOADED_FILE) {
            failed_tests.push(file.trim_end_matches('.').to_owned());
        }
        match line.strip_prefix(FAILED_EXAMPLE) {
            Some(example) if is_in_the_list => failed_tests.push(example.to_owned()),
            _ => is_in_the_list = line == START_OF_THE_LIST,
        }
    }
    failed_tests
}
