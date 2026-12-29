use std::collections::BTreeMap;
use std::path::Path;

use artel_proto::BodyReference;
use jiff::civil::Date;

use super::JournalError;
use super::chain::Chain;
use super::day_files::DayFiles;
use super::day_on_the_disk::DayOnTheDisk;
use super::day_to_write_on::day_to_write_on;
use super::journal_end::JournalEnd;
use super::known_event::KnownEvent;
use super::verified_journal::VerifiedJournal;
use super::written_event::WrittenEvent;
use crate::fingerprint::Fingerprint;

pub(super) struct JournalReading {
    pub(super) days: BTreeMap<Date, Vec<KnownEvent>>,
}

impl JournalReading {
    pub(super) fn by_the_ledgers(journal_directory: &Path) -> Result<Self, JournalError> {
        let mut days = BTreeMap::new();
        for day in DayFiles::days_on_the_disk(journal_directory)? {
            let on_the_disk = DayOnTheDisk::read(DayFiles::of_day(journal_directory, day))?;
            if on_the_disk.has_a_ledger() {
                days.insert(day, known(&on_the_disk.events_in_the_ledger()?));
            }
        }
        Ok(Self { days })
    }

    pub(super) fn with_the_days_without_a_ledger(
        mut self,
        journal_directory: &Path,
        fingerprint_of_the_text: impl Fn(&BodyReference) -> Result<Option<Fingerprint>, JournalError>,
    ) -> Result<Self, JournalError> {
        for day in DayFiles::days_on_the_disk(journal_directory)? {
            if self.days.contains_key(&day) {
                continue;
            }
            let on_the_disk = DayOnTheDisk::read(DayFiles::of_day(journal_directory, day))?;
            let written = on_the_disk.events_in_the_day_file(&fingerprint_of_the_text)?;
            self.days.insert(day, known(&written));
        }
        Ok(self)
    }

    pub(super) fn number_of_events(&self) -> usize {
        self.days.values().map(Vec::len).sum()
    }

    pub(super) fn verified_by(&self, end: &JournalEnd) -> Option<VerifiedJournal> {
        let last_write = known(&end.last_write);
        let mut chain = Chain::without_events();
        let mut chains = vec![chain];
        for event in self.days.values().flatten() {
            chain = chain.followed_by([event]);
            chains.push(chain);
        }
        let events_before_the_last_write = chains
            .iter()
            .rposition(|chain| chain.followed_by(&last_write) == end.chain)?;

        let mut days: BTreeMap<Date, Vec<KnownEvent>> = BTreeMap::new();
        let events = self
            .days
            .iter()
            .flat_map(|(day, events)| events.iter().map(|event| (*day, *event)));
        for (day, event) in events.take(events_before_the_last_write) {
            days.entry(day).or_default().push(event);
        }
        let day_of_the_last_write = end.last_write.first().map(|written| {
            let last_day = days.last_key_value().map(|(day, _)| *day);
            day_to_write_on(written.event.occurrence.time, last_day)
        });
        if let Some(day) = day_of_the_last_write {
            days.entry(day).or_default().extend(last_write);
        }
        Some(VerifiedJournal {
            days,
            day_of_the_last_write,
        })
    }
}

fn known(written: &[WrittenEvent]) -> Vec<KnownEvent> {
    written.iter().map(WrittenEvent::known).collect()
}
