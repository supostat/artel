pub(super) fn has_the_whole_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(start, _)| {
        let before = text[..start].chars().next_back();
        let after = text[start + word.len()..].chars().next();
        !before.is_some_and(is_a_part_of_a_word) && !after.is_some_and(is_a_part_of_a_word)
    })
}

fn is_a_part_of_a_word(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_'
}
