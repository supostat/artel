const FAILURE: &str = " FAIL  ";
const SEPARATOR_OF_THE_NAMES: &str = " > ";
const START_OF_THE_ATTEMPTS: &str = " (";
const FIRST_ATTEMPT: &str = "initial run";
const NEXT_ATTEMPTS: [&str; 3] = [" retry", " repeat", " times"];

pub(super) fn failed_tests_in(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| line.strip_prefix(FAILURE))
        .filter_map(failed_test_in)
        .map(str::to_owned)
        .collect()
}

fn failed_test_in(failure: &str) -> Option<&str> {
    if failure.contains(SEPARATOR_OF_THE_NAMES) {
        return Some(without_the_attempts(failure));
    }
    let (file, file_again) = failure.strip_suffix(" ]")?.split_once(" [ ")?;
    file.ends_with(file_again).then_some(file)
}

fn without_the_attempts(test: &str) -> &str {
    test.strip_suffix(')')
        .and_then(|test| test.rsplit_once(START_OF_THE_ATTEMPTS))
        .filter(|(_, attempts)| attempts.split(", ").all(is_an_attempt))
        .map_or(test, |(name, _)| name)
}

fn is_an_attempt(text: &str) -> bool {
    text.ends_with(FIRST_ATTEMPT)
        || (text.starts_with(|character: char| character.is_ascii_digit())
            && NEXT_ATTEMPTS.iter().any(|attempt| text.ends_with(attempt)))
}
