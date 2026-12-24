mod body_store;
mod day_file;
mod journal_error;

use std::fs;
use std::path::PathBuf;

use artel_proto::{BodyReference, Event, EventKind, Occurrence};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::data_directory::ProjectDirectory;
use body_store::BodyStore;
use day_file::DayFile;

pub use journal_error::JournalError;

pub struct Journal {
    project: String,
    journal_directory: PathBuf,
    body_store: BodyStore,
    last_sequence_number: u64,
    last_day: Option<Date>,
}

impl Journal {
    pub fn open(
        project_directory: &ProjectDirectory,
        opened_at: Timestamp,
    ) -> Result<Self, JournalError> {
        let journal_directory = project_directory.journal_directory();
        fs::create_dir_all(&journal_directory).map_err(JournalError::io(&journal_directory))?;
        let day_files = DayFile::list_in_day_order(&journal_directory)?;
        let last_day_file = day_files.last();
        let repair = match last_day_file {
            Some(day_file) => {
                day_file
                    .drop_torn_line()?
                    .map(|dropped_bytes| EventKind::JournalRepaired {
                        file: day_file.file_name(),
                        dropped_bytes,
                    })
            }
            None => None,
        };
        let mut journal = Self {
            project: project_directory.name().to_owned(),
            body_store: BodyStore::new(project_directory.bodies_directory()),
            last_sequence_number: last_sequence_number_in(&day_files)?,
            last_day: last_day_file.map(DayFile::day),
            journal_directory,
        };
        if let Some(repair) = repair {
            journal.append(Occurrence::new(opened_at, repair))?;
        }
        Ok(journal)
    }

    pub fn append(&mut self, occurrence: Occurrence) -> Result<Event, JournalError> {
        self.record(occurrence, None)
    }

    pub fn append_with_body(
        &mut self,
        occurrence: Occurrence,
        body: &[u8],
    ) -> Result<Event, JournalError> {
        self.record(occurrence, Some(body))
    }

    pub fn read_after(&self, last_seen_sequence_number: u64) -> Result<Vec<Event>, JournalError> {
        let day_files = DayFile::list_in_day_order(&self.journal_directory)?;
        let first_unseen_sequence_number = last_seen_sequence_number.saturating_add(1);
        let mut day_files_with_unseen_events = Vec::new();
        for day_file in day_files.iter().rev() {
            day_files_with_unseen_events.push(day_file);
            let starts_before_the_first_unseen_event = day_file
                .first_sequence_number()?
                .is_some_and(|first| first <= first_unseen_sequence_number);
            if starts_before_the_first_unseen_event {
                break;
            }
        }
        let mut unseen_events = Vec::new();
        for day_file in day_files_with_unseen_events.into_iter().rev() {
            unseen_events.extend(
                day_file
                    .events()?
                    .into_iter()
                    .filter(|event| event.sequence_number > last_seen_sequence_number),
            );
        }
        Ok(unseen_events)
    }

    pub fn last_sequence_number(&self) -> u64 {
        self.last_sequence_number
    }

    pub fn read_body(&self, reference: &BodyReference) -> Result<Vec<u8>, JournalError> {
        self.body_store.read(reference)
    }

    fn record(
        &mut self,
        occurrence: Occurrence,
        body: Option<&[u8]>,
    ) -> Result<Event, JournalError> {
        let sequence_number = self.last_sequence_number + 1;
        let day = self.day_file_day_for(occurrence.time);
        let body_reference = body
            .map(|body| self.body_store.store(day, sequence_number, body))
            .transpose()?;
        let event = Event::new(
            sequence_number,
            self.project.clone(),
            occurrence,
            body_reference,
        );
        DayFile::of_day(&self.journal_directory, day).append(&event)?;
        self.last_sequence_number = sequence_number;
        self.last_day = Some(day);
        Ok(event)
    }

    fn day_file_day_for(&self, time: Timestamp) -> Date {
        let utc_day = TimeZone::UTC.to_datetime(time).date();
        self.last_day
            .map_or(utc_day, |last_day| last_day.max(utc_day))
    }
}

fn last_sequence_number_in(day_files_in_day_order: &[DayFile]) -> Result<u64, JournalError> {
    for day_file in day_files_in_day_order.iter().rev() {
        if let Some(last_event) = day_file.events()?.pop() {
            return Ok(last_event.sequence_number);
        }
    }
    Ok(0)
}
