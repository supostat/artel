pub(super) fn value_of<'text>(variable: &str, env_file: &'text str) -> Option<&'text str> {
    env_file
        .lines()
        .rev()
        .find_map(|line| {
            let assignment = line.trim_start();
            let (name, value) = assignment
                .strip_prefix("export ")
                .unwrap_or(assignment)
                .split_once('=')?;
            (name.trim() == variable).then(|| unquoted(value))
        })
        .filter(|value| !value.is_empty())
}

pub(super) fn unquoted(value: &str) -> &str {
    let value = value.trim();
    for quote in ['"', '\''] {
        if let Some((quoted, _)) = value
            .strip_prefix(quote)
            .and_then(|value| value.split_once(quote))
        {
            return quoted;
        }
    }
    value
        .split_once(" #")
        .map_or(value, |(value, _comment)| value.trim_end())
}
