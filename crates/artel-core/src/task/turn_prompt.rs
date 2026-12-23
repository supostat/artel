use artel_proto::BodyReference;

use super::{HarnessNote, QuestionAnswer};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnPrompt {
    pub notes: Vec<HarnessNote>,
    pub answers: Vec<QuestionAnswer>,
    pub messages: Vec<BodyReference>,
}

impl TurnPrompt {
    pub fn render<ReadError>(
        &self,
        read_body: impl Fn(&BodyReference) -> Result<Vec<u8>, ReadError>,
        output_tail_lines: u32,
    ) -> Result<String, ReadError> {
        let mut parts = Vec::new();
        for note in &self.notes {
            parts.push(note.text(&read_body, output_tail_lines)?);
        }
        for answer in &self.answers {
            parts.push(format!(
                "The human answered your question \"{}\": {}",
                answer.question, answer.answer
            ));
        }
        for message in &self.messages {
            parts.push(String::from_utf8_lossy(&read_body(message)?).into_owned());
        }
        Ok(parts.join("\n\n"))
    }
}
