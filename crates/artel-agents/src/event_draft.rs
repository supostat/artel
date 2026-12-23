use artel_proto::{EventKind, Occurrence};
use jiff::Timestamp;

#[derive(Debug, Clone, PartialEq)]
pub struct EventDraft {
    pub occurrence: Occurrence,
    pub body: Option<String>,
}

impl EventDraft {
    pub(crate) fn of_turn(turn: Option<u64>, kind: EventKind, body: Option<String>) -> Self {
        Self {
            occurrence: Occurrence {
                turn,
                ..Occurrence::new(Timestamp::now(), kind)
            },
            body,
        }
    }
}
