use artel_proto::{BodyReference, EventKind};

#[derive(Clone)]
pub(super) struct Finding {
    pub(super) kind: EventKind,
    pub(super) text: Option<Vec<u8>>,
}

impl Finding {
    pub(super) fn repair(file: String, dropped_bytes: u64) -> Self {
        Self {
            kind: EventKind::JournalRepaired {
                file,
                dropped_bytes,
            },
            text: None,
        }
    }

    pub(super) fn in_a_file(
        file: String,
        foreign_lines: &[Vec<u8>],
        something_else_was_there: bool,
        returned: usize,
        lost: Vec<u64>,
    ) -> Option<Self> {
        let foreign = foreign_lines.len() + usize::from(something_else_was_there);
        if foreign == 0 && returned == 0 && lost.is_empty() {
            return None;
        }
        Some(Self {
            kind: EventKind::ForeignLinesFound {
                file,
                foreign: foreign as u64,
                returned: returned as u64,
                lost,
                unverified: None,
            },
            text: (!foreign_lines.is_empty()).then(|| foreign_lines.concat()),
        })
    }

    pub(super) fn lines_nobody_can_verify(ledger: String, lines: usize) -> Self {
        Self {
            kind: EventKind::ForeignLinesFound {
                file: ledger,
                foreign: 0,
                returned: 0,
                lost: Vec::new(),
                unverified: Some(lines as u64),
            },
            text: None,
        }
    }

    pub(super) fn place_of_a_text_taken(reference: &BodyReference) -> Self {
        Self {
            kind: EventKind::ForeignLinesFound {
                file: reference.as_str().to_owned(),
                foreign: 1,
                returned: 0,
                lost: Vec::new(),
                unverified: None,
            },
            text: None,
        }
    }

    pub(super) fn lost_text(
        reference: &BodyReference,
        sequence_number: u64,
        something_else_was_there: bool,
    ) -> Self {
        Self {
            kind: EventKind::ForeignLinesFound {
                file: reference.as_str().to_owned(),
                foreign: u64::from(something_else_was_there),
                returned: 0,
                lost: vec![sequence_number],
                unverified: None,
            },
            text: None,
        }
    }
}
