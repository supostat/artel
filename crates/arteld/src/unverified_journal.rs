use artel_proto::{Event, EventKind, UnverifiedJournalReason};

pub struct UnverifiedJournal {
    pub number: u64,
    reason: UnverifiedJournalReason,
    lines: u64,
}

impl UnverifiedJournal {
    pub fn told_by(event: &Event) -> Option<Self> {
        let EventKind::UnverifiedJournalFound { reason, lines } = event.occurrence.kind else {
            return None;
        };
        Some(Self {
            number: event.sequence_number,
            reason,
            lines,
        })
    }

    pub fn somebody_it_may_hide(project: &str) -> String {
        format!("somebody the unverified journal of project `{project}` may hide")
    }

    pub fn cause(&self) -> &'static str {
        match self.reason {
            UnverifiedJournalReason::RecordMissing => {
                "arteld has no record of where this journal ended"
            }
            UnverifiedJournalReason::RecordDiffers => {
                "the journal differs from the record arteld kept of it"
            }
        }
    }

    pub fn summary(&self) -> String {
        format!(
            "event {}: {}, lines taken without a check: {}",
            self.number,
            self.cause(),
            self.lines
        )
    }
}
