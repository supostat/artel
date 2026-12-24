use artel_proto::{EventKind, Occurrence};
use jiff::Timestamp;

use super::EventDraft;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentRejection {
    pub agent: String,
    pub reason: String,
    pub printed: String,
    pub rejected_at: Timestamp,
}

impl AgentRejection {
    pub fn draft(&self) -> EventDraft {
        EventDraft {
            occurrence: Occurrence {
                agent: Some(self.agent.clone()),
                ..Occurrence::new(
                    self.rejected_at,
                    EventKind::AgentRejected {
                        reason: self.reason.clone(),
                    },
                )
            },
            body: (!self.printed.is_empty()).then(|| self.printed.clone()),
            came_late: false,
        }
    }
}
