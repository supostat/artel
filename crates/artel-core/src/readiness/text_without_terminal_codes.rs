const ESCAPE: char = '\u{1b}';
const START_OF_A_CONTROL_SEQUENCE: char = '[';

pub(super) fn text_without_terminal_codes(text: &str) -> String {
    let mut plain_text = String::with_capacity(text.len());
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        if character != ESCAPE {
            plain_text.push(character);
        } else if characters.next() == Some(START_OF_A_CONTROL_SEQUENCE) {
            let _end_of_the_sequence = characters.find(|character| ('@'..='~').contains(character));
        }
    }
    plain_text
}
