pub(super) fn declares_target(makefile: &str, target: &str) -> bool {
    makefile
        .lines()
        .filter_map(names_before_the_prerequisites)
        .any(|names| names.split_whitespace().any(|name| name == target))
}

fn names_before_the_prerequisites(line: &str) -> Option<&str> {
    if line.starts_with(|first: char| first.is_whitespace() || first == '#') {
        return None;
    }
    let (names, rest) = line.split_once(':')?;
    let is_an_assignment = names.contains('=') || rest.trim_start_matches(':').starts_with('=');
    (!is_an_assignment).then_some(names)
}
