mod accepted_lines;
mod appended_file;
mod body_store;
mod day_files;
mod day_on_the_disk;
mod expected_text;
mod file_in_place;
mod file_stamp;
mod finding;
mod inspected_day;
mod journal_error;
mod known_day;
mod known_event;
mod places_in_the_known_order;
mod put_aside;
mod stamps_of_the_day;
mod stored_text;
mod unfinished_ledger;
mod written_event;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::mem;
use std::path::PathBuf;

use artel_proto::{BodyReference, Event, Occurrence};
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::data_directory::ProjectDirectory;
use accepted_lines::AcceptedLines;
use body_store::BodyStore;
use day_files::DayFiles;
use day_on_the_disk::DayOnTheDisk;
use finding::Finding;
use inspected_day::InspectedDay;
use known_day::KnownDay;
use unfinished_ledger::UnfinishedLedger;
use written_event::WrittenEvent;

pub use journal_error::JournalError;

pub struct Journal {
    project: String,
    journal_directory: PathBuf,
    body_store: BodyStore,
    days: BTreeMap<Date, KnownDay>,
    last_sequence_number: u64,
    noticed_days: RefCell<BTreeSet<Date>>,
    waiting_findings: Vec<Finding>,
    events_about_the_findings: Vec<Event>,
}

impl Journal {
    pub fn open(
        project_directory: &ProjectDirectory,
        opened_at: Timestamp,
    ) -> Result<Self, JournalError> {
        let mut journal = Self::without_events(project_directory)?;
        journal.take_in_what_is_on_the_disk(opened_at)?;
        journal.events_about_the_findings.clear();
        Ok(journal)
    }

    pub fn begin(
        project_directory: &ProjectDirectory,
        begun_at: Timestamp,
    ) -> Result<Self, JournalError> {
        let mut journal = Self::without_events(project_directory)?;
        journal.put_in_order_every_day(begun_at)?;
        journal.events_about_the_findings.clear();
        Ok(journal)
    }

    fn without_events(project_directory: &ProjectDirectory) -> Result<Self, JournalError> {
        let journal_directory = project_directory.journal_directory();
        fs::create_dir_all(&journal_directory).map_err(JournalError::io(&journal_directory))?;
        Ok(Self {
            project: project_directory.name().to_owned(),
            body_store: BodyStore::new(project_directory.bodies_directory()),
            journal_directory,
            days: BTreeMap::new(),
            last_sequence_number: 0,
            noticed_days: RefCell::default(),
            waiting_findings: Vec::new(),
            events_about_the_findings: Vec::new(),
        })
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
        let mut unseen_events = Vec::new();
        for (day, known_day) in &self.days {
            if !known_day.has_events_after(last_seen_sequence_number) {
                continue;
            }
            let events =
                match known_day.events_when_the_day_file_is_whole(last_seen_sequence_number)? {
                    Some(events) => events,
                    None => {
                        self.noticed_days.borrow_mut().insert(*day);
                        known_day.inspect()?.events
                    }
                };
            unseen_events.extend(
                events
                    .into_iter()
                    .map(|written| written.event)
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

    pub fn put_in_order_what_reading_noticed(
        &mut self,
        noticed_at: Timestamp,
    ) -> Result<(), JournalError> {
        self.body_store
            .put_aside_the_noticed_texts(&mut self.waiting_findings)?;
        let noticed_days = self.noticed_days.take();
        for day in &noticed_days {
            if let Some(known_day) = self.days.get_mut(day) {
                known_day.stamps = None;
            }
        }
        self.put_in_order(noticed_days, noticed_at)
    }

    pub fn put_in_order_every_day(&mut self, checked_at: Timestamp) -> Result<(), JournalError> {
        let mut days = DayFiles::days_on_the_disk(&self.journal_directory)?;
        days.extend(self.days.keys());
        self.put_in_order(days, checked_at)?;
        UnfinishedLedger::of(&self.journal_directory).finish()
    }

    pub fn take_the_events_about_the_findings(&mut self) -> Vec<Event> {
        mem::take(&mut self.events_about_the_findings)
    }

    fn record(
        &mut self,
        occurrence: Occurrence,
        body: Option<&[u8]>,
    ) -> Result<Event, JournalError> {
        let time = occurrence.time;
        let day = self.day_of_an_event_at(time);
        self.put_in_order(BTreeSet::from([day]), time)?;
        let sequence_number = self.last_sequence_number + 1;
        let (written, finding) =
            self.event_with_its_text(day, sequence_number, occurrence, body)?;
        let known_day = self.days.entry(day).or_insert_with(|| {
            KnownDay::without_events(DayFiles::of_day(&self.journal_directory, day))
        });
        known_day.stamps = known_day.files.append(&written, known_day.stamps)?;
        known_day.events.push(written.known());
        self.last_sequence_number = sequence_number;
        self.waiting_findings.extend(finding);
        let _the_next_write_meets_the_failure_again =
            self.put_in_order(BTreeSet::from([day]), time);
        Ok(written.event)
    }

    fn event_with_its_text(
        &mut self,
        day: Date,
        sequence_number: u64,
        occurrence: Occurrence,
        body: Option<&[u8]>,
    ) -> Result<(WrittenEvent, Option<Finding>), JournalError> {
        let stored_text = body
            .map(|body| self.body_store.store(day, sequence_number, body))
            .transpose()?;
        let finding = stored_text
            .as_ref()
            .filter(|stored| stored.place_was_taken)
            .map(|stored| Finding::place_of_a_text_taken(&stored.reference));
        let fingerprint = stored_text.as_ref().map(|stored| stored.fingerprint);
        let event = Event::new(
            sequence_number,
            self.project.clone(),
            occurrence,
            stored_text.map(|stored| stored.reference),
        );
        Ok((WrittenEvent::new(event, fingerprint)?, finding))
    }

    fn take_in_what_is_on_the_disk(&mut self, opened_at: Timestamp) -> Result<(), JournalError> {
        let mut days_on_the_disk = Vec::new();
        let mut any_day_has_a_ledger = false;
        for day in DayFiles::days_on_the_disk(&self.journal_directory)? {
            let files = DayFiles::of_day(&self.journal_directory, day);
            any_day_has_a_ledger |= files.stamps()?.ledger.is_some();
            days_on_the_disk.push(files);
        }
        let unfinished_ledger = UnfinishedLedger::of(&self.journal_directory);
        let accepts_a_day_without_a_ledger = !any_day_has_a_ledger || unfinished_ledger.is_left();
        if accepts_a_day_without_a_ledger && !days_on_the_disk.is_empty() {
            unfinished_ledger.begin()?;
        }

        let mut days_out_of_order = BTreeMap::new();
        let mut accepted_lines = AcceptedLines::default();
        for files in days_on_the_disk {
            let day = files.day();
            let on_the_disk = DayOnTheDisk::read(files)?;
            let inspected = if on_the_disk.has_a_ledger() {
                on_the_disk.compared_with_its_ledger()?
            } else if accepts_a_day_without_a_ledger {
                let accepted = on_the_disk.accepted_without_a_ledger(|reference| {
                    self.body_store.fingerprint_on_the_disk(reference)
                })?;
                accepted_lines.count(&accepted);
                accepted
            } else {
                on_the_disk.compared_with(&[])
            };
            accepted_lines.look_for_the_mark_of_a_ledger_in(&inspected);
            self.know(&inspected);
            if !inspected.is_in_order() {
                days_out_of_order.insert(day, inspected);
            }
        }
        self.waiting_findings
            .extend(accepted_lines.finding_when_the_ledger_is_lost());
        self.settle(days_out_of_order, opened_at)?;
        unfinished_ledger.finish()
    }

    fn know(&mut self, inspected: &InspectedDay) {
        self.body_store.expect_the_texts_of(&inspected.events);
        self.body_store
            .recall_the_lost_texts_named_in(&inspected.events);
        let known_day = inspected.known();
        let Some(last_number_of_the_day) = known_day.last_sequence_number() else {
            return;
        };
        self.last_sequence_number = self.last_sequence_number.max(last_number_of_the_day);
        self.days.insert(inspected.files.day(), known_day);
    }

    fn put_in_order(&mut self, days: BTreeSet<Date>, at: Timestamp) -> Result<(), JournalError> {
        let mut inspected_days = BTreeMap::new();
        for day in days {
            if !self.is_untouched(day)? {
                inspected_days.insert(day, self.inspect(day)?);
            }
        }
        self.settle(inspected_days, at)
    }

    fn is_untouched(&self, day: Date) -> Result<bool, JournalError> {
        match self.days.get(&day) {
            Some(known_day) => known_day.is_untouched(),
            None => self.day_without_events(day).is_untouched(),
        }
    }

    fn inspect(&self, day: Date) -> Result<InspectedDay, JournalError> {
        match self.days.get(&day) {
            Some(known_day) => known_day.inspect(),
            None => self.day_without_events(day).inspect(),
        }
    }

    fn day_without_events(&self, day: Date) -> KnownDay {
        KnownDay::without_events(DayFiles::of_day(&self.journal_directory, day))
    }

    fn settle(
        &mut self,
        mut inspected_days: BTreeMap<Date, InspectedDay>,
        at: Timestamp,
    ) -> Result<(), JournalError> {
        let anything_is_found = !self.waiting_findings.is_empty()
            || inspected_days
                .values()
                .any(|inspected| !inspected.findings.is_empty());
        if anything_is_found {
            let day_of_the_reports = self.day_of_an_event_at(at);
            let inspected_day_of_the_reports = match inspected_days.remove(&day_of_the_reports) {
                Some(inspected) => inspected,
                None => self.inspect(day_of_the_reports)?,
            };
            let mut findings = VecDeque::from(self.waiting_findings.clone());
            for inspected in inspected_days
                .values()
                .chain([&inspected_day_of_the_reports])
            {
                inspected.keep_what_is_foreign()?;
                findings.extend(inspected.findings.iter().cloned());
            }
            self.report(findings, inspected_day_of_the_reports, at)?;
        }
        for (day, inspected) in inspected_days {
            let stamps = match inspected.stamps_of_the_day_in_order {
                Some(stamps) => Some(stamps),
                None => inspected.files.write_anew(&inspected.events)?,
            };
            if let Some(known_day) = self.days.get_mut(&day) {
                *known_day = KnownDay {
                    stamps,
                    ..inspected.known()
                };
            }
        }
        Ok(())
    }

    fn report(
        &mut self,
        mut findings: VecDeque<Finding>,
        mut inspected: InspectedDay,
        at: Timestamp,
    ) -> Result<(), JournalError> {
        let day = inspected.files.day();
        let mut sequence_number = self.last_sequence_number;
        let mut events = Vec::new();
        while let Some(Finding { kind, text }) = findings.pop_front() {
            sequence_number += 1;
            let (written, finding_about_its_text) = self.event_with_its_text(
                day,
                sequence_number,
                Occurrence::new(at, kind),
                text.as_deref(),
            )?;
            findings.extend(finding_about_its_text);
            events.push(written.event.clone());
            inspected.events.push(written);
        }
        let stamps = inspected.files.write_anew(&inspected.events)?;
        self.days.insert(
            day,
            KnownDay {
                stamps,
                ..inspected.known()
            },
        );
        self.last_sequence_number = sequence_number;
        self.waiting_findings.clear();
        self.events_about_the_findings.extend(events);
        Ok(())
    }

    fn day_of_an_event_at(&self, time: Timestamp) -> Date {
        let utc_day = TimeZone::UTC.to_datetime(time).date();
        self.days
            .last_key_value()
            .map_or(utc_day, |(last_day, _)| utc_day.max(*last_day))
    }
}
