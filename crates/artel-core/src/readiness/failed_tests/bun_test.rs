const START_OF_A_RUN: &str = "bun test v";
const START_OF_A_GROUP_IN_CI: &str = "::group::";
const ENDINGS_OF_FILES: [&str; 8] = [".ts", ".tsx", ".js", ".jsx", ".mts", ".mjs", ".cts", ".cjs"];
const STARTS_OF_A_FAILURE: [&str; 2] = ["(fail) ", "✗ "];
const FAILURE_OF_THE_WHOLE_FILE: &str = "# Unhandled error between tests";
const START_OF_THE_DURATION: &str = " [";
const END_OF_THE_DURATION: &str = "ms]";
const START_OF_THE_ATTEMPT: &str = " (attempt ";

pub(super) fn failed_tests_in(output: &str) -> Vec<String> {
    let mut failed_tests = Vec::new();
    let mut file_of_the_tests = None;
    let lines_of_the_run = output
        .lines()
        .skip_while(|line| !line.starts_with(START_OF_A_RUN));
    for line in lines_of_the_run {
        if let Some(file) = file_started_by(line) {
            file_of_the_tests = Some(file);
        } else if let Some(file) = file_of_the_tests {
            if line == FAILURE_OF_THE_WHOLE_FILE {
                failed_tests.push(file.to_owned());
            } else if let Some(test) = failed_test_in(line) {
                failed_tests.push(format!("{file} > {test}"));
            }
        }
    }
    failed_tests
}

fn file_started_by(line: &str) -> Option<&str> {
    line.strip_prefix(START_OF_A_GROUP_IN_CI)
        .unwrap_or(line)
        .strip_suffix(':')
        .filter(|file| ENDINGS_OF_FILES.iter().any(|ending| file.ends_with(ending)))
}

fn failed_test_in(line: &str) -> Option<&str> {
    STARTS_OF_A_FAILURE
        .iter()
        .find_map(|start| line.strip_prefix(start))
        .map(|failure| without_the_attempt(without_the_duration(failure)))
}

fn without_the_duration(failure: &str) -> &str {
    failure
        .strip_suffix(END_OF_THE_DURATION)
        .and_then(|failure| failure.rsplit_once(START_OF_THE_DURATION))
        .filter(|(_, duration)| duration.parse::<f64>().is_ok())
        .map_or(failure, |(test, _)| test)
}

fn without_the_attempt(test: &str) -> &str {
    test.strip_suffix(')')
        .and_then(|test| test.rsplit_once(START_OF_THE_ATTEMPT))
        .filter(|(_, number)| number.parse::<u32>().is_ok())
        .map_or(test, |(test, _)| test)
}
