pub(super) fn declares_recipe_without_required_arguments(justfile: &str, recipe: &str) -> bool {
    justfile
        .lines()
        .filter_map(words_before_the_dependencies)
        .any(|header| {
            let mut words = header.split_whitespace();
            words
                .next()
                .is_some_and(|name| name.trim_start_matches('@') == recipe)
                && words.all(may_be_left_out)
        })
}

fn words_before_the_dependencies(line: &str) -> Option<&str> {
    if line.starts_with(|first: char| first.is_whitespace() || first == '#') {
        return None;
    }
    let mut open_quote = None;
    let end_of_the_header = line.char_indices().find_map(|(position, character)| {
        match (open_quote, character) {
            (None, '\'' | '"' | '`') => open_quote = Some(character),
            (None, ':') => return Some(position),
            (Some(quote), _) if quote == character => open_quote = None,
            _ => {}
        }
        None
    })?;
    let is_an_assignment = line[end_of_the_header..].starts_with(":=");
    (!is_an_assignment).then(|| &line[..end_of_the_header])
}

fn may_be_left_out(parameter: &str) -> bool {
    parameter.starts_with('*') || parameter.contains('=')
}
