pub fn visible_line(line: &str) -> String {
    let mut visible = String::with_capacity(line.len());
    for character in line.chars() {
        if character.is_control() {
            visible.extend(character.escape_default());
        } else {
            visible.push(character);
        }
    }
    visible
}
