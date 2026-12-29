use artel_proto::{BodyReference, Event};

use crate::foreign_finding::ForeignFinding;
use crate::unverified_journal::UnverifiedJournal;

pub enum JournalFinding {
    ForeignLines(ForeignFinding),
    UnverifiedJournal(UnverifiedJournal),
}

impl JournalFinding {
    pub fn told_by(event: &Event) -> Option<Self> {
        ForeignFinding::told_by(event)
            .map(Self::ForeignLines)
            .or_else(|| UnverifiedJournal::told_by(event).map(Self::UnverifiedJournal))
    }

    pub fn number(&self) -> u64 {
        match self {
            Self::ForeignLines(finding) => finding.number,
            Self::UnverifiedJournal(unverified) => unverified.number,
        }
    }

    pub fn unverified_journal(&self) -> Option<&UnverifiedJournal> {
        match self {
            Self::ForeignLines(_) => None,
            Self::UnverifiedJournal(unverified) => Some(unverified),
        }
    }

    pub fn foreign_lines(&self) -> Option<&BodyReference> {
        match self {
            Self::ForeignLines(finding) => finding.foreign_lines.as_ref(),
            Self::UnverifiedJournal(_) => None,
        }
    }

    pub fn summary(&self) -> String {
        match self {
            Self::ForeignLines(finding) => finding.summary(),
            Self::UnverifiedJournal(unverified) => unverified.summary(),
        }
    }
}
