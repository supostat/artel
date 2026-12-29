use artel_proto::BodyReference;

use super::JournalError;
use super::day_files::DayFiles;
use super::file_in_place::FileInPlace;
use super::finding::Finding;
use super::inspected_day::InspectedDay;
use super::known_event::KnownEvent;
use super::places_in_the_known_order::places_in_the_known_order;
use super::stamps_of_the_day::StampsOfTheDay;
use super::written_event::{WrittenEvent, whole_line};
use crate::fingerprint::Fingerprint;

type KeyOfTheRecord = (Option<Fingerprint>, Fingerprint);

pub(super) struct DayOnTheDisk {
    files: DayFiles,
    stamps_before_reading: StampsOfTheDay,
    ledger: FileInPlace,
    day_file: FileInPlace,
}

impl DayOnTheDisk {
    pub(super) fn read(files: DayFiles) -> Result<Self, JournalError> {
        Ok(Self {
            stamps_before_reading: files.stamps()?,
            ledger: FileInPlace::at(&files.ledger())?,
            day_file: FileInPlace::at(&files.day_file())?,
            files,
        })
    }

    pub(super) fn has_a_ledger(&self) -> bool {
        !self.ledger.is_absent()
    }

    pub(super) fn events_in_the_ledger(&self) -> Result<Vec<WrittenEvent>, JournalError> {
        if self.ledger.is_unreadable() {
            return Err(JournalError::Unreadable {
                path: self.files.ledger(),
            });
        }
        Ok(self
            .ledger
            .lines()
            .into_iter()
            .filter(|record| whole_line(record).is_some())
            .filter_map(WrittenEvent::read_from_the_ledger)
            .collect())
    }

    pub(super) fn events_in_the_day_file(
        &self,
        fingerprint_of_the_text: impl Fn(&BodyReference) -> Result<Option<Fingerprint>, JournalError>,
    ) -> Result<Vec<WrittenEvent>, JournalError> {
        if self.day_file.is_unreadable() {
            return Err(JournalError::Unreadable {
                path: self.files.day_file(),
            });
        }
        let mut events = Vec::new();
        for line in self.day_file.lines() {
            let Some(mut written) =
                whole_line(line).and_then(|line| WrittenEvent::read_from(line, None).ok())
            else {
                continue;
            };
            if let Some(reference) = &written.event.body {
                written.text = fingerprint_of_the_text(reference)?;
            }
            events.push(written);
        }
        Ok(events)
    }

    fn refuse_whole_lines_that_are_not_events(&self) -> Result<(), JournalError> {
        let lines = self.day_file.lines().into_iter().enumerate();
        for (index, line) in lines.filter(|(_, line)| line.ends_with(b"\n")) {
            WrittenEvent::refuse_all_but_an_event(line).map_err(|source| {
                JournalError::MalformedLine {
                    path: self.files.day_file(),
                    line_number: index + 1,
                    source,
                }
            })?;
        }
        Ok(())
    }

    pub(super) fn compared_with(self, known: &[KnownEvent]) -> InspectedDay {
        self.compared_with_all_but_the_lost(known, &[])
    }

    fn compared_with_all_but_the_lost(
        self,
        known: &[KnownEvent],
        last_write: &[WrittenEvent],
    ) -> InspectedDay {
        let records = self.ledger.lines();
        let lines = self.day_file.lines();
        let places_of_the_records = places_in_the_known_order(
            &known
                .iter()
                .map(|event| (event.text, event.line))
                .collect::<Vec<_>>(),
            &records
                .iter()
                .map(|record| key_of_the_record(record))
                .collect::<Vec<_>>(),
        );
        let places_of_the_lines = places_in_the_known_order(
            &known.iter().map(|event| event.line).collect::<Vec<_>>(),
            &lines
                .iter()
                .map(|line| key_of_the_line(line))
                .collect::<Vec<_>>(),
        );

        let mut events_in_place: Vec<Option<WrittenEvent>> = known.iter().map(|_| None).collect();
        let found_in_the_ledger =
            records
                .iter()
                .zip(&places_of_the_records)
                .filter_map(|(record, place)| {
                    Some(((*place)?, WrittenEvent::parts_of_the_record(record)?.1))
                });
        let found_in_the_day_file = lines
            .iter()
            .zip(&places_of_the_lines)
            .filter_map(|(line, place)| Some(((*place)?, whole_line(line)?)));
        let kept_by_the_end_of_the_journal = (known.len() - last_write.len()..)
            .zip(last_write)
            .map(|(place, written)| (place, written.line.as_str()));
        for (place, line) in found_in_the_ledger
            .chain(found_in_the_day_file)
            .chain(kept_by_the_end_of_the_journal)
        {
            if events_in_place[place].is_none() {
                events_in_place[place] = WrittenEvent::read_from(line, known[place].text).ok();
            }
        }
        let lost: Vec<u64> = known
            .iter()
            .zip(&events_in_place)
            .filter(|(_, written)| written.is_none())
            .map(|(event, _)| event.sequence_number)
            .collect();

        let foreign_records = foreign_among(&records, &places_of_the_records);
        let foreign_lines = foreign_among(&lines, &places_of_the_lines);
        let kept = known.len() - lost.len();
        let findings: Vec<Finding> = [
            Finding::in_a_file(
                self.files.name_of_the_ledger(),
                &foreign_records,
                self.ledger.is_something_else(),
                kept - in_place(&places_of_the_records),
                Vec::new(),
            ),
            Finding::in_a_file(
                self.files.name_of_the_day_file(),
                &foreign_lines,
                self.day_file.is_something_else(),
                kept - in_place(&places_of_the_lines),
                lost,
            ),
        ]
        .into_iter()
        .flatten()
        .collect();

        InspectedDay {
            events: events_in_place.into_iter().flatten().collect(),
            foreign_lines: [foreign_records, foreign_lines].concat().concat(),
            stamps_of_the_day_in_order: findings.is_empty().then_some(self.stamps_before_reading),
            findings,
            files: self.files,
        }
    }

    pub(super) fn compared_after_a_stop(
        mut self,
        known: &[KnownEvent],
        last_write: &[WrittenEvent],
    ) -> InspectedDay {
        let records: Vec<String> = last_write
            .iter()
            .map(WrittenEvent::record_of_the_ledger)
            .collect();
        let lines: Vec<String> = last_write
            .iter()
            .map(WrittenEvent::line_of_the_day_file)
            .collect();
        let known_records: Vec<KeyOfTheRecord> =
            known.iter().map(|event| (event.text, event.line)).collect();
        let known_lines: Vec<Fingerprint> = known.iter().map(|event| event.line).collect();

        let ledger_is_completed =
            self.ledger
                .complete_the_last_write(&known_records, &records, key_of_the_record);
        let bytes_dropped_from_the_ledger = if ledger_is_completed {
            Some(0)
        } else {
            self.ledger.drop_the_torn_end()
        };
        let day_file_is_completed =
            self.day_file
                .complete_the_last_write(&known_lines, &lines, key_of_the_line);
        let repair_of_the_ledger = bytes_dropped_from_the_ledger
            .map(|dropped_bytes| Finding::repair(self.files.name_of_the_ledger(), dropped_bytes));
        let repair_of_the_day_file =
            day_file_is_completed.then(|| Finding::repair(self.files.name_of_the_day_file(), 0));
        let repairs: Vec<Finding> = repair_of_the_ledger
            .into_iter()
            .chain(repair_of_the_day_file)
            .collect();

        let mut inspected = self.compared_with_all_but_the_lost(known, last_write);
        if !repairs.is_empty() {
            inspected.stamps_of_the_day_in_order = None;
            inspected.findings.splice(0..0, repairs);
        }
        inspected
    }

    pub(super) fn accepted_without_a_ledger(
        mut self,
        fingerprint_of_the_text: impl Fn(&BodyReference) -> Result<Option<Fingerprint>, JournalError>,
    ) -> Result<InspectedDay, JournalError> {
        self.refuse_whole_lines_that_are_not_events()?;
        let events = self.events_in_the_day_file(fingerprint_of_the_text)?;
        let findings = self
            .day_file
            .drop_the_torn_end()
            .map(|dropped_bytes| Finding::repair(self.files.name_of_the_day_file(), dropped_bytes))
            .into_iter()
            .collect();
        Ok(InspectedDay {
            files: self.files,
            events,
            findings,
            foreign_lines: Vec::new(),
            stamps_of_the_day_in_order: None,
        })
    }
}

fn key_of_the_record(record: &[u8]) -> Option<KeyOfTheRecord> {
    WrittenEvent::parts_of_the_record(record)
        .map(|(text, line)| (text, Fingerprint::of(line.as_bytes())))
}

fn key_of_the_line(line: &[u8]) -> Option<Fingerprint> {
    whole_line(line).map(|line| Fingerprint::of(line.as_bytes()))
}

fn foreign_among(lines: &[&[u8]], places: &[Option<usize>]) -> Vec<Vec<u8>> {
    lines
        .iter()
        .zip(places)
        .filter(|(_, place)| place.is_none())
        .map(|(line, _)| {
            let without_a_newline = line.strip_suffix(b"\n").unwrap_or(line);
            [without_a_newline, b"\n"].concat()
        })
        .collect()
}

fn in_place(places: &[Option<usize>]) -> usize {
    places.iter().flatten().count()
}
