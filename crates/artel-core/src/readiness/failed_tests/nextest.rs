const START_OF_A_RUN: &str = "Starting ";
const START_OF_THE_SUMMARY: &str = "Summary [";
const STATUSES_OF_A_PASSED_TEST: [&str; 4] = ["LEAK", "SLOW", "SLOW + LEAK", "SKIP"];
const END_OF_A_PASSED_STATUS: &str = "PASS";
const STATUS_OF_A_TEST_PASSED_AT_LAST: &str = "FLAKY";

pub(super) fn failed_tests_in(output: &str) -> Vec<String> {
    let mut failed_tests = Vec::new();
    let mut is_in_the_summary = false;
    for line in output.lines() {
        let text = line.trim_start();
        if text.starts_with(START_OF_THE_SUMMARY) {
            is_in_the_summary = true;
        } else if text.starts_with(START_OF_A_RUN) {
            is_in_the_summary = false;
        } else if is_in_the_summary {
            failed_tests.extend(failed_test_in(text));
        }
    }
    failed_tests
}

fn failed_test_in(line: &str) -> Option<String> {
    let (status, measured_test) = line.split_once(" [")?;
    let (duration, numbered_test) = measured_test.split_once("] ")?;
    if !is_a_duration(duration) || is_passed(status) {
        return None;
    }
    let test = match numbered_test.strip_prefix('(') {
        Some(numbered_test) => numbered_test.split_once(") ")?.1,
        None => numbered_test,
    };
    Some(test.to_owned())
}

fn is_a_duration(text: &str) -> bool {
    text.trim_start()
        .strip_suffix('s')
        .is_some_and(|seconds| seconds.parse::<f64>().is_ok())
}

fn is_passed(status: &str) -> bool {
    STATUSES_OF_A_PASSED_TEST.contains(&status)
        || status.ends_with(END_OF_A_PASSED_STATUS)
        || status.starts_with(STATUS_OF_A_TEST_PASSED_AT_LAST)
}
