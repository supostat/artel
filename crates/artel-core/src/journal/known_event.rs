use crate::fingerprint::Fingerprint;

#[derive(Debug, Clone, Copy)]
pub(super) struct KnownEvent {
    pub(super) sequence_number: u64,
    pub(super) line: Fingerprint,
    pub(super) text: Option<Fingerprint>,
}
