use super::JournalError;
use super::day_files::DayFiles;
use super::finding::Finding;
use super::known_day::KnownDay;
use super::stamps_of_the_day::StampsOfTheDay;
use super::written_event::WrittenEvent;

pub(super) struct InspectedDay {
    pub(super) files: DayFiles,
    pub(super) events: Vec<WrittenEvent>,
    pub(super) findings: Vec<Finding>,
    pub(super) foreign_lines: Vec<u8>,
    pub(super) stamps_of_the_day_in_order: Option<StampsOfTheDay>,
}

impl InspectedDay {
    pub(super) fn is_in_order(&self) -> bool {
        self.stamps_of_the_day_in_order.is_some()
    }

    pub(super) fn keep_what_is_foreign(&self) -> Result<(), JournalError> {
        if self.is_in_order() {
            return Ok(());
        }
        self.files.keep_foreign_lines(&self.foreign_lines)?;
        self.files.put_aside_everything_but_files()
    }

    pub(super) fn known(&self) -> KnownDay {
        KnownDay {
            files: self.files.clone(),
            events: self.events.iter().map(WrittenEvent::known).collect(),
            stamps: self.stamps_of_the_day_in_order,
        }
    }
}
