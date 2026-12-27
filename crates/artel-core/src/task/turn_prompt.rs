use artel_proto::BodyReference;

use super::words_of_the_human::words_of_the_human;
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
        parts.extend(words_of_the_human(
            &self.answers,
            &self.messages,
            &read_body,
        )?);
        Ok(parts.join("\n\n"))
    }

    pub(super) fn notes_to_repeat_after_an_interruption(self) -> Vec<HarnessNote> {
        let mut notes_to_repeat = Vec::new();
        let mut answers_to_repeat = Vec::new();
        let mut messages_to_repeat = Vec::new();
        for note in self.notes {
            match note {
                HarnessNote::RedQuickCheck { .. }
                | HarnessNote::GateFailure { .. }
                | HarnessNote::BranchNotReady { .. }
                | HarnessNote::ProtectedFilesRejected { .. }
                | HarnessNote::TestCountRejected { .. }
                | HarnessNote::Rework { .. }
                | HarnessNote::StepsSkipped { .. }
                | HarnessNote::ReturnedByTheHuman { .. } => {
                    notes_to_repeat.push(note);
                }
                HarnessNote::WordsOfTheInterruptedTurn { answers, messages } => {
                    answers_to_repeat = answers;
                    messages_to_repeat = messages;
                }
                HarnessNote::Instruction { .. }
                | HarnessNote::Interruption { .. }
                | HarnessNote::Reminder
                | HarnessNote::ReadySignalDropped => {}
            }
        }
        answers_to_repeat.extend(self.answers);
        messages_to_repeat.extend(self.messages);
        if !answers_to_repeat.is_empty() || !messages_to_repeat.is_empty() {
            notes_to_repeat.push(HarnessNote::WordsOfTheInterruptedTurn {
                answers: answers_to_repeat,
                messages: messages_to_repeat,
            });
        }
        notes_to_repeat
    }
}
