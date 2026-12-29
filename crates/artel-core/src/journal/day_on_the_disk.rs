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

    pub(super) fn compared_with(self, known: &[KnownEvent]) -> InspectedDay {
        let records = self.ledger.lines();
        let lines = self.day_file.lines();
        let places_of_the_records = places_in_the_known_order(
            &known
                .iter()
                .map(|event| (event.text, event.line))
                .collect::<Vec<_>>(),
            &records
                .iter()
                .map(|record| {
                    WrittenEvent::parts_of_the_record(record)
                        .map(|(text, line)| (text, Fingerprint::of(line.as_bytes())))
                })
                .collect::<Vec<_>>(),
        );
        let places_of_the_lines = places_in_the_known_order(
            &known.iter().map(|event| event.line).collect::<Vec<_>>(),
            &lines
                .iter()
                .map(|line| whole_line(line).map(|line| Fingerprint::of(line.as_bytes())))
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
        for (place, line) in found_in_the_ledger.chain(found_in_the_day_file) {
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

    pub(super) fn compared_with_its_ledger(mut self) -> Result<InspectedDay, JournalError> {
        if self.ledger.is_unreadable() {
            return Err(JournalError::Unreadable {
                path: self.files.ledger(),
            });
        }
        let mut repairs = Vec::new();
        if let Some(dropped_bytes) = self.ledger.drop_the_torn_end() {
            repairs.push(Finding::repair(
                self.files.name_of_the_ledger(),
                dropped_bytes,
            ));
        }
        let written: Vec<WrittenEvent> = self
            .ledger
            .lines()
            .into_iter()
            .filter_map(WrittenEvent::read_from_the_ledger)
            .collect();
        let lines: Vec<String> = written
            .iter()
            .map(WrittenEvent::line_of_the_day_file)
            .collect();
        if self.day_file.complete_the_last_line(&lines) {
            repairs.push(Finding::repair(self.files.name_of_the_day_file(), 0));
        }
        let known: Vec<KnownEvent> = written.iter().map(WrittenEvent::known).collect();
        let mut inspected = self.compared_with(&known);
        if !repairs.is_empty() {
            inspected.stamps_of_the_day_in_order = None;
            inspected.findings.splice(0..0, repairs);
        }
        Ok(inspected)
    }

    pub(super) fn accepted_without_a_ledger(
        mut self,
        fingerprint_of_the_text: impl Fn(&BodyReference) -> Result<Option<Fingerprint>, JournalError>,
    ) -> Result<InspectedDay, JournalError> {
        if self.day_file.is_unreadable() {
            return Err(JournalError::Unreadable {
                path: self.files.day_file(),
            });
        }
        let findings = self
            .day_file
            .drop_the_torn_end()
            .map(|dropped_bytes| Finding::repair(self.files.name_of_the_day_file(), dropped_bytes))
            .into_iter()
            .collect();
        let mut events = Vec::new();
        for (index, line) in self.day_file.lines().into_iter().enumerate() {
            let mut written = WrittenEvent::read_from_the_day_file(line).map_err(|source| {
                JournalError::MalformedLine {
                    path: self.files.day_file(),
                    line_number: index + 1,
                    source,
                }
            })?;
            if let Some(reference) = &written.event.body {
                written.text = fingerprint_of_the_text(reference)?;
            }
            events.push(written);
        }
        Ok(InspectedDay {
            files: self.files,
            events,
            findings,
            foreign_lines: Vec::new(),
            stamps_of_the_day_in_order: None,
        })
    }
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
