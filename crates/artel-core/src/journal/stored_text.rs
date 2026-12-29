use artel_proto::BodyReference;

use crate::fingerprint::Fingerprint;

pub(super) struct StoredText {
    pub(super) reference: BodyReference,
    pub(super) fingerprint: Fingerprint,
    pub(super) place_was_taken: bool,
}
