use super::JournalError;
use super::day_files::DayFiles;
use super::day_on_the_disk::DayOnTheDisk;
use super::file_in_place::FileInPlace;
use super::inspected_day::InspectedDay;
use super::known_event::KnownEvent;
use super::stamps_of_the_day::StampsOfTheDay;
use super::written_event::{WrittenEvent, whole_line};
use crate::fingerprint::Fingerprint;

pub(super) struct KnownDay {
    pub(super) files: DayFiles,
    pub(super) events: Vec<KnownEvent>,
    pub(super) stamps: Option<StampsOfTheDay>,
}

impl KnownDay {
    pub(super) fn without_events(files: DayFiles) -> Self {
        Self {
            files,
            events: Vec::new(),
            stamps: Some(StampsOfTheDay::default()),
        }
    }

    pub(super) fn is_untouched(&self) -> Result<bool, JournalError> {
        let Some(stamps) = self.stamps else {
            return Ok(false);
        };
        Ok(self.files.stamps()? == stamps)
    }

    pub(super) fn last_sequence_number(&self) -> Option<u64> {
        self.events.iter().map(|event| event.sequence_number).max()
    }

    pub(super) fn has_events_after(&self, sequence_number: u64) -> bool {
        self.last_sequence_number()
            .is_some_and(|last| last > sequence_number)
    }

    pub(super) fn inspect(&self) -> Result<InspectedDay, JournalError> {
        Ok(DayOnTheDisk::read(self.files.clone())?.compared_with(&self.events))
    }

    pub(super) fn events_when_the_day_file_is_whole(
        &self,
        after_sequence_number: u64,
    ) -> Result<Option<Vec<WrittenEvent>>, JournalError> {
        let day_file = FileInPlace::at(&self.files.day_file())?;
        let lines = day_file.lines();
        if lines.len() != self.events.len() || day_file.is_something_else() {
            return Ok(None);
        }
        let mut events = Vec::new();
        for (line, known) in lines.into_iter().zip(&self.events) {
            let Some(line) =
                whole_line(line).filter(|line| Fingerprint::of(line.as_bytes()) == known.line)
            else {
                return Ok(None);
            };
            if known.sequence_number > after_sequence_number {
                let Ok(written) = WrittenEvent::read_from(line, known.text) else {
                    return Ok(None);
                };
                events.push(written);
            }
        }
        Ok(Some(events))
    }
}
