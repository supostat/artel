use artel_proto::{EventKind, Occurrence};
use jiff::Timestamp;

#[derive(Debug, Clone, PartialEq)]
pub struct EventDraft {
    pub occurrence: Occurrence,
    pub body: Option<String>,
    pub came_late: bool,
}

impl EventDraft {
    pub(crate) fn of_turn(turn: Option<u64>, kind: EventKind, body: Option<String>) -> Self {
        Self {
            occurrence: Occurrence {
                turn,
                ..Occurrence::new(Timestamp::now(), kind)
            },
            body,
            came_late: false,
        }
    }

    pub(crate) fn late_for_turn(turn: u64, kind: EventKind, body: Option<String>) -> Self {
        Self {
            came_late: true,
            ..Self::of_turn(Some(turn), kind, body)
        }
    }
}
