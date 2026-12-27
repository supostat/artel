const FAILED_FILE: &str = "FAIL ";
const PASSED_FILE: &str = "PASS ";
const START_OF_THE_DURATION: &str = " (";
const FAILURE: &str = "  ● ";
const PRINTED_BY_THE_TESTS: &str = "Console";
const FAILURE_OF_THE_WHOLE_FILE: &str = "Test suite failed to run";

pub(super) fn failed_tests_in(output: &str) -> Vec<String> {
    let mut failed_tests = Vec::new();
    let mut failed_file = None;
    for line in output.lines() {
        let text = line.trim_start();
        if let Some(file) = text.strip_prefix(FAILED_FILE) {
            failed_file = Some(without_the_duration(file.trim()));
        } else if text.starts_with(PASSED_FILE) {
            failed_file = None;
        } else if let (Some(file), Some(failure)) = (failed_file, line.strip_prefix(FAILURE)) {
            match failure {
                PRINTED_BY_THE_TESTS => {}
                FAILURE_OF_THE_WHOLE_FILE => failed_tests.push(file.to_owned()),
                test => failed_tests.push(format!("{file} › {test}")),
            }
        }
    }
    failed_tests
}

fn without_the_duration(file: &str) -> &str {
    match file.rsplit_once(START_OF_THE_DURATION) {
        Some((file, duration)) if duration.ends_with(')') => file,
        _ => file,
    }
}
