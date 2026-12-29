use std::fmt::{self, Display, Formatter};

use sha2::{Digest, Sha256};

use super::known_event::KnownEvent;
use crate::fingerprint::Fingerprint;

const WITHOUT_A_TEXT: [u8; 1] = [0];
const WITH_A_TEXT: [u8; 1] = [1];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Chain(Fingerprint);

impl Chain {
    pub(super) fn without_events() -> Self {
        Self(Fingerprint::of(&[]))
    }

    pub(super) fn written_as(text: &str) -> Option<Self> {
        Fingerprint::written_as(text).map(Self)
    }

    pub(super) fn followed_by<'events>(
        self,
        events: impl IntoIterator<Item = &'events KnownEvent>,
    ) -> Self {
        events.into_iter().fold(self, Self::with_the_next_event)
    }

    fn with_the_next_event(self, event: &KnownEvent) -> Self {
        let mut link = Sha256::new_with_prefix(self.0.bytes());
        link.update(event.line.bytes());
        match &event.text {
            Some(text) => {
                link.update(WITH_A_TEXT);
                link.update(text.bytes());
            }
            None => link.update(WITHOUT_A_TEXT),
        }
        Self(Fingerprint::from(link))
    }
}

impl Display for Chain {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}
