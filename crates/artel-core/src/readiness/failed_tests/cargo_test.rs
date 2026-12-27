const FAILED_RESULT: &str = "test result: FAILED";
const INDENT_OF_THE_LIST: &str = "    ";
const TARGET: &str = "to rerun pass `";

pub(super) fn failed_tests_in(output: &str) -> Vec<String> {
    let lines: Vec<&str> = output.lines().collect();
    let mut failed_tests = Vec::new();
    for (position, _) in lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.starts_with(FAILED_RESULT))
    {
        let target = lines[position + 1..]
            .iter()
            .take_while(|line| !line.starts_with(FAILED_RESULT))
            .find_map(|line| target_in(line));
        let listed_tests = lines[..position]
            .iter()
            .rev()
            .skip_while(|line| line.is_empty())
            .map_while(|line| line.strip_prefix(INDENT_OF_THE_LIST));
        failed_tests.extend(listed_tests.map(|test| match target {
            Some(target) => format!("{target} {test}"),
            None => test.to_owned(),
        }));
    }
    failed_tests
}

fn target_in(line: &str) -> Option<&str> {
    let (_, target) = line.split_once(TARGET)?;
    target.strip_suffix('`')
}
