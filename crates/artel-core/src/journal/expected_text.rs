use super::file_in_place::FileInPlace;
use crate::fingerprint::Fingerprint;

pub(super) struct ExpectedText {
    pub(super) sequence_number: u64,
    pub(super) fingerprint: Fingerprint,
    pub(super) is_reported_as_lost: bool,
}

impl ExpectedText {
    pub(super) fn new(sequence_number: u64, fingerprint: Fingerprint) -> Self {
        Self {
            sequence_number,
            fingerprint,
            is_reported_as_lost: false,
        }
    }

    pub(super) fn found_in(&self, file: FileInPlace) -> Option<Vec<u8>> {
        file.into_content()
            .filter(|content| Fingerprint::of(content) == self.fingerprint)
    }
}
