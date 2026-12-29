mod appended_file;
mod body_store;
mod chain;
mod day_files;
mod day_on_the_disk;
mod day_to_write_on;
mod expected_text;
mod file_in_place;
mod file_stamp;
mod finding;
mod inspected_day;
mod journal_end;
mod journal_end_file;
mod journal_error;
mod journal_reading;
mod known_day;
mod known_event;
mod places_in_the_known_order;
mod stamps_of_the_day;
mod stored_text;
mod verified_journal;
mod written_event;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::mem;
use std::path::PathBuf;
use std::slice;

use artel_proto::{BodyReference, Event, Occurrence, UnverifiedJournalReason};
use jiff::Timestamp;
use jiff::civil::Date;

use crate::daemon_record::DaemonRecord;
use crate::data_directory::ProjectDirectory;
use body_store::BodyStore;
use chain::Chain;
use day_files::DayFiles;
use day_on_the_disk::DayOnTheDisk;
use day_to_write_on::day_to_write_on;
use finding::Finding;
use inspected_day::InspectedDay;
use journal_end::JournalEnd;
use journal_end_file::JournalEndFile;
use journal_reading::JournalReading;
use known_day::KnownDay;
use verified_journal::VerifiedJournal;
use written_event::WrittenEvent;

pub use journal_error::JournalError;

pub struct Journal {
    project: String,
    journal_directory: PathBuf,
    body_store: BodyStore,
    end_file: JournalEndFile,
    chain: Chain,
    days: BTreeMap<Date, KnownDay>,
    last_sequence_number: u64,
    noticed_days: RefCell<BTreeSet<Date>>,
    waiting_findings: Vec<Finding>,
    events_about_the_findings: Vec<Event>,
}

impl Journal {
    pub fn open(
        project_directory: &ProjectDirectory,
        daemon_record: &DaemonRecord,
        opened_at: Timestamp,
    ) -> Result<Self, JournalError> {
        let mut journal = Self::without_events(project_directory, daemon_record)?;
        let end = journal.end_file.read();
        let the_record_is_whole = daemon_record.data_directory().is_some();
        journal.take_in_what_is_on_the_disk(end, the_record_is_whole, opened_at)?;
        journal.events_about_the_findings.clear();
        Ok(journal)
    }

    pub fn begin(
        project_directory: &ProjectDirectory,
        daemon_record: &DaemonRecord,
        begun_at: Timestamp,
    ) -> Result<Self, JournalError> {
        let mut journal = Self::without_events(project_directory, daemon_record)?;
        let end = JournalEnd::as_text(journal.chain, &[]);
        journal.end_file.advance_to(end, || Ok(()))?;
        journal.put_in_order_every_day(begun_at)?;
        journal.events_about_the_findings.clear();
        Ok(journal)
    }

    fn without_events(
        project_directory: &ProjectDirectory,
        daemon_record: &DaemonRecord,
    ) -> Result<Self, JournalError> {
        let journal_directory = project_directory.journal_directory();
        fs::create_dir_all(&journal_directory).map_err(JournalError::io(&journal_directory))?;
        let project = project_directory.name();
        Ok(Self {
            project: project.to_owned(),
            body_store: BodyStore::new(project_directory.bodies_directory()),
            end_file: JournalEndFile::at(daemon_record.file_with_the_end_of_the_journal(project)),
            chain: Chain::without_events(),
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

    pub fn number_of_the_next_event(&self) -> Result<u64, JournalError> {
        self.number_after(self.last_sequence_number)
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
        self.put_in_order(days, checked_at)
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
        let sequence_number = self.number_of_the_next_event()?;
        let (written, finding) =
            self.event_with_its_text(day, sequence_number, occurrence, body)?;
        let known_event = written.known();
        let chain = self.chain.followed_by([&known_event]);
        let known_day = self.days.entry(day).or_insert_with(|| {
            KnownDay::without_events(DayFiles::of_day(&self.journal_directory, day))
        });
        known_day.stamps = self.end_file.advance_to(
            JournalEnd::as_text(chain, slice::from_ref(&written)),
            || known_day.files.append(&written, known_day.stamps),
        )?;
        known_day.events.push(known_event);
        self.chain = chain;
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

    fn take_in_what_is_on_the_disk(
        &mut self,
        end: Option<JournalEnd>,
        the_record_is_whole: bool,
        opened_at: Timestamp,
    ) -> Result<(), JournalError> {
        let trusted_end = end.as_ref().filter(|_| the_record_is_whole);
        let by_the_ledgers = JournalReading::by_the_ledgers(&self.journal_directory)?;
        if let Some(end) = trusted_end
            && let Some(verified) = by_the_ledgers.verified_by(end)
        {
            return self.take_in_the_verified(verified, end, opened_at);
        }
        let with_the_day_files = by_the_ledgers
            .with_the_days_without_a_ledger(&self.journal_directory, |reference| {
                self.body_store.fingerprint_on_the_disk(reference)
            })?;
        if let Some(end) = trusted_end
            && let Some(verified) = with_the_day_files.verified_by(end)
        {
            return self.take_in_the_verified(verified, end, opened_at);
        }
        let reason = match trusted_end {
            Some(_) => UnverifiedJournalReason::RecordDiffers,
            None => UnverifiedJournalReason::RecordMissing,
        };
        self.last_sequence_number = end.map_or(0, |end| end.last_sequence_number);
        self.take_in_the_unverified(&with_the_day_files, reason, opened_at)
    }

    fn take_in_the_verified(
        &mut self,
        verified: VerifiedJournal,
        end: &JournalEnd,
        opened_at: Timestamp,
    ) -> Result<(), JournalError> {
        let mut days = DayFiles::days_on_the_disk(&self.journal_directory)?;
        days.extend(verified.days.keys());
        let mut days_out_of_order = BTreeMap::new();
        for day in days {
            let known = verified.days.get(&day).map_or(&[][..], Vec::as_slice);
            let last_write = if verified.day_of_the_last_write == Some(day) {
                end.last_write.as_slice()
            } else {
                &[]
            };
            let on_the_disk = DayOnTheDisk::read(DayFiles::of_day(&self.journal_directory, day))?;
            let inspected = on_the_disk.compared_after_a_stop(known, last_write);
            self.take_in(inspected, &mut days_out_of_order);
        }
        self.chain = end.chain;
        self.settle(days_out_of_order, opened_at)
    }

    fn take_in_the_unverified(
        &mut self,
        reading: &JournalReading,
        reason: UnverifiedJournalReason,
        opened_at: Timestamp,
    ) -> Result<(), JournalError> {
        let mut days_out_of_order = BTreeMap::new();
        for day in reading.days.keys() {
            let on_the_disk = DayOnTheDisk::read(DayFiles::of_day(&self.journal_directory, *day))?;
            let inspected = if on_the_disk.has_a_ledger() {
                let written = on_the_disk.events_in_the_ledger()?;
                let known: Vec<_> = written.iter().map(WrittenEvent::known).collect();
                let last_write = &written[written.len().saturating_sub(1)..];
                on_the_disk.compared_after_a_stop(&known, last_write)
            } else {
                on_the_disk.accepted_without_a_ledger(|reference| {
                    self.body_store.fingerprint_on_the_disk(reference)
                })?
            };
            self.take_in(inspected, &mut days_out_of_order);
        }
        self.waiting_findings.push(Finding::unverified_journal(
            reason,
            reading.number_of_events(),
        ));
        self.settle(days_out_of_order, opened_at)
    }

    fn take_in(
        &mut self,
        inspected: InspectedDay,
        days_out_of_order: &mut BTreeMap<Date, InspectedDay>,
    ) {
        self.know(&inspected);
        if !inspected.is_in_order() {
            days_out_of_order.insert(inspected.files.day(), inspected);
        }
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
            let chain = self
                .chain_before(day_of_the_reports, &inspected_days)
                .followed_by(&inspected_day_of_the_reports.known().events);
            self.report(findings, inspected_day_of_the_reports, chain, at)?;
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

    fn chain_before(
        &self,
        day_of_the_reports: Date,
        inspected_days: &BTreeMap<Date, InspectedDay>,
    ) -> Chain {
        self.days.range(..day_of_the_reports).fold(
            Chain::without_events(),
            |chain, (day, known_day)| match inspected_days.get(day) {
                Some(inspected) => chain.followed_by(&inspected.known().events),
                None => chain.followed_by(&known_day.events),
            },
        )
    }

    fn report(
        &mut self,
        mut findings: VecDeque<Finding>,
        mut inspected: InspectedDay,
        chain_before_the_reports: Chain,
        at: Timestamp,
    ) -> Result<(), JournalError> {
        let day = inspected.files.day();
        let events_before_the_reports = inspected.events.len();
        let mut sequence_number = self.last_sequence_number;
        let mut events = Vec::new();
        while let Some(Finding { kind, text }) = findings.pop_front() {
            sequence_number = self.number_after(sequence_number)?;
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
        let reports = &inspected.events[events_before_the_reports..];
        let known_reports: Vec<_> = reports.iter().map(WrittenEvent::known).collect();
        let chain = chain_before_the_reports.followed_by(&known_reports);
        let stamps = self
            .end_file
            .advance_to(JournalEnd::as_text(chain, reports), || {
                inspected.files.write_anew(&inspected.events)
            })?;
        self.days.insert(
            day,
            KnownDay {
                stamps,
                ..inspected.known()
            },
        );
        self.chain = chain;
        self.last_sequence_number = sequence_number;
        self.waiting_findings.clear();
        self.events_about_the_findings.extend(events);
        Ok(())
    }

    fn number_after(&self, last: u64) -> Result<u64, JournalError> {
        last.checked_add(1)
            .ok_or_else(|| JournalError::NoNumberIsLeft {
                project: self.project.clone(),
                last,
            })
    }

    fn day_of_an_event_at(&self, time: Timestamp) -> Date {
        let last_day = self.days.last_key_value().map(|(day, _)| *day);
        day_to_write_on(time, last_day)
    }
}
