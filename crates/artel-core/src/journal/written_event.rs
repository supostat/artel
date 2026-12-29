use artel_proto::Event;

use super::JournalError;
use super::known_event::KnownEvent;
use crate::fingerprint::Fingerprint;

const NO_TEXT: &str = "-";

pub(super) struct WrittenEvent {
    pub(super) event: Event,
    pub(super) line: String,
    pub(super) text: Option<Fingerprint>,
}

impl WrittenEvent {
    pub(super) fn new(event: Event, text: Option<Fingerprint>) -> Result<Self, JournalError> {
        let line =
            serde_json::to_string(&event).map_err(|source| JournalError::UnwritableEvent {
                sequence_number: event.sequence_number,
                source,
            })?;
        Ok(Self { event, line, text })
    }

    pub(super) fn read_from(
        line: &str,
        text: Option<Fingerprint>,
    ) -> Result<Self, serde_json::Error> {
        Ok(Self {
            event: serde_json::from_str(line)?,
            line: line.to_owned(),
            text,
        })
    }

    pub(super) fn read_from_the_day_file(line: &[u8]) -> Result<Self, serde_json::Error> {
        let line_without_a_newline = line.strip_suffix(b"\n").unwrap_or(line);
        Ok(Self {
            event: serde_json::from_slice(line_without_a_newline)?,
            line: String::from_utf8_lossy(line_without_a_newline).into_owned(),
            text: None,
        })
    }

    pub(super) fn read_from_the_ledger(record: &[u8]) -> Option<Self> {
        let (text, line) = Self::parts_of_the_record(record)?;
        Self::read_from(line, text).ok()
    }

    pub(super) fn parts_of_the_record(record: &[u8]) -> Option<(Option<Fingerprint>, &str)> {
        let (text, line) = whole_line(record)?.split_once(' ')?;
        if text == NO_TEXT {
            return Some((None, line));
        }
        Some((Some(Fingerprint::written_as(text)?), line))
    }

    pub(super) fn known(&self) -> KnownEvent {
        KnownEvent {
            sequence_number: self.event.sequence_number,
            line: Fingerprint::of(self.line.as_bytes()),
            text: self.text,
        }
    }

    pub(super) fn line_of_the_day_file(&self) -> String {
        format!("{}\n", self.line)
    }

    pub(super) fn record_of_the_ledger(&self) -> String {
        match self.text {
            Some(text) => format!("{text} {}\n", self.line),
            None => format!("{NO_TEXT} {}\n", self.line),
        }
    }
}

pub(super) fn whole_line(line: &[u8]) -> Option<&str> {
    str::from_utf8(line.strip_suffix(b"\n")?).ok()
}
