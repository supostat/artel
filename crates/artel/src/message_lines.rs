use artel_proto::ListedMessage;

use crate::wire_name::wire_name;

pub fn message_lines(message: &ListedMessage) -> Result<Vec<String>, serde_json::Error> {
    let mut lines = vec![format!(
        "message {}\t{}",
        message.number,
        wire_name(&message.delivery)?
    )];
    lines.extend(message.text.lines().map(|line| format!("\ttext\t{line}")));
    Ok(lines)
}
