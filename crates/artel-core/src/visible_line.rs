use std::path::Path;

pub fn visible_path(path: &Path) -> String {
    visible_line(path.as_os_str().as_encoded_bytes())
}

pub fn visible_line(line: &[u8]) -> String {
    let mut visible = String::with_capacity(line.len());
    for chunk in line.utf8_chunks() {
        for character in chunk.valid().chars() {
            if character.is_control() || shows_nothing_or_turns_the_text(character) {
                visible.extend(character.escape_default());
            } else {
                visible.push(character);
            }
        }
        visible.extend(chunk.invalid().iter().map(|byte| format!("\\x{byte:02x}")));
    }
    visible
}

fn shows_nothing_or_turns_the_text(character: char) -> bool {
    matches!(
        character,
        '\u{ad}'
            | '\u{61c}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}'
    )
}
