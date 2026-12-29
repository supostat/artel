use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use artel_proto::{BodyReference, EventKind};
use jiff::civil::Date;

use super::JournalError;
use super::expected_text::ExpectedText;
use super::file_in_place::FileInPlace;
use super::finding::Finding;
use super::stored_text::StoredText;
use super::written_event::WrittenEvent;
use crate::fingerprint::Fingerprint;
use crate::put_aside::put_aside;

const FOREIGN: &str = "foreign";

pub(super) struct BodyStore {
    bodies_directory: PathBuf,
    expected_texts: BTreeMap<String, ExpectedText>,
    number_after_the_last_known_event: u64,
    noticed_foreign_texts: RefCell<BTreeSet<String>>,
}

impl BodyStore {
    pub(super) fn new(bodies_directory: PathBuf) -> Self {
        Self {
            bodies_directory,
            expected_texts: BTreeMap::new(),
            number_after_the_last_known_event: 1,
            noticed_foreign_texts: RefCell::default(),
        }
    }

    pub(super) fn expect_the_texts_of(&mut self, events: &[WrittenEvent]) {
        for written in events {
            self.number_after_the_last_known_event = self
                .number_after_the_last_known_event
                .max(written.event.sequence_number.saturating_add(1));
            if let Some((reference, fingerprint)) = written.event.body.as_ref().zip(written.text) {
                self.expected_texts.insert(
                    reference.as_str().to_owned(),
                    ExpectedText::new(written.event.sequence_number, fingerprint),
                );
            }
        }
    }

    pub(super) fn recall_the_lost_texts_named_in(&mut self, events: &[WrittenEvent]) {
        for written in events {
            if let EventKind::ForeignLinesFound { file, lost, .. } = &written.event.occurrence.kind
                && !lost.is_empty()
                && let Some(expected) = self.expected_texts.get_mut(file)
            {
                expected.is_reported_as_lost = true;
            }
        }
    }

    pub(super) fn store(
        &mut self,
        day: Date,
        sequence_number: u64,
        body: &[u8],
    ) -> Result<StoredText, JournalError> {
        let reference = BodyReference::new(format!("{day}/{sequence_number}.txt"));
        let day_directory = self.bodies_directory.join(day.to_string());
        fs::create_dir_all(&day_directory).map_err(JournalError::io(&day_directory))?;
        let path = self.bodies_directory.join(reference.as_str());
        let place_was_taken = self.free_the_place_of(&reference, sequence_number, &path)?;
        let mut file = File::create_new(&path).map_err(JournalError::io(&path))?;
        if let Err(source) = file.write_all(body) {
            let _the_text_is_not_whole = fs::remove_file(&path);
            return Err(JournalError::io(&path)(source));
        }
        let fingerprint = Fingerprint::of(body);
        self.expected_texts.insert(
            reference.as_str().to_owned(),
            ExpectedText::new(sequence_number, fingerprint),
        );
        Ok(StoredText {
            reference,
            fingerprint,
            place_was_taken,
        })
    }

    fn free_the_place_of(
        &self,
        reference: &BodyReference,
        sequence_number: u64,
        path: &Path,
    ) -> Result<bool, JournalError> {
        let occupant = FileInPlace::at(path)?;
        if occupant.is_absent() {
            return Ok(false);
        }
        let may_be_left_by_a_crash = sequence_number == self.number_after_the_last_known_event
            && !occupant.is_something_else();
        let is_left_by_a_failed_write = self
            .expected_texts
            .get(reference.as_str())
            .is_some_and(|expected| expected.found_in(occupant).is_some());
        if is_left_by_a_failed_write {
            fs::remove_file(path).map_err(JournalError::io(path))?;
            return Ok(false);
        }
        put_aside(path, &path.with_extension(FOREIGN)).map_err(JournalError::io(path))?;
        Ok(!may_be_left_by_a_crash)
    }

    pub(super) fn read(&self, reference: &BodyReference) -> Result<Vec<u8>, JournalError> {
        let path = self.path_of(reference)?;
        let Some(expected) = self.expected_texts.get(reference.as_str()) else {
            return Err(JournalError::UnknownText {
                reference: reference.as_str().to_owned(),
            });
        };
        if let Some(text) = expected.found_in(FileInPlace::at(&path)?) {
            return Ok(text);
        }
        if !expected.is_reported_as_lost {
            self.noticed_foreign_texts
                .borrow_mut()
                .insert(reference.as_str().to_owned());
        }
        Err(JournalError::ForeignText {
            reference: reference.as_str().to_owned(),
            sequence_number: expected.sequence_number,
        })
    }

    pub(super) fn fingerprint_on_the_disk(
        &self,
        reference: &BodyReference,
    ) -> Result<Option<Fingerprint>, JournalError> {
        let Ok(path) = self.path_of(reference) else {
            return Ok(None);
        };
        Ok(FileInPlace::at(&path)?.content().map(Fingerprint::of))
    }

    pub(super) fn put_aside_the_noticed_texts(
        &mut self,
        findings: &mut Vec<Finding>,
    ) -> Result<(), JournalError> {
        for reference in self.noticed_foreign_texts.take() {
            let Some(expected) = self.expected_texts.get_mut(&reference) else {
                continue;
            };
            let path = self.bodies_directory.join(&reference);
            let found = FileInPlace::at(&path)?;
            let something_else_was_there = !found.is_absent();
            if expected.found_in(found).is_some() {
                continue;
            }
            if something_else_was_there {
                put_aside(&path, &path.with_extension(FOREIGN)).map_err(JournalError::io(&path))?;
            }
            expected.is_reported_as_lost = true;
            findings.push(Finding::lost_text(
                &BodyReference::new(reference),
                expected.sequence_number,
                something_else_was_there,
            ));
        }
        Ok(())
    }

    fn path_of(&self, reference: &BodyReference) -> Result<PathBuf, JournalError> {
        let path_inside_store = Path::new(reference.as_str());
        let stays_inside_store = path_inside_store
            .components()
            .all(|component| matches!(component, Component::Normal(_)));
        if !stays_inside_store {
            return Err(JournalError::BodyReferenceOutsideStore {
                reference: reference.as_str().to_owned(),
            });
        }
        Ok(self.bodies_directory.join(path_inside_store))
    }
}
