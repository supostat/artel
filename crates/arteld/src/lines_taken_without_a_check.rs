use artel_proto::{Event, EventKind};

use crate::unverified_journal::UnverifiedJournal;

const LONGEST_SHOWN_PART: usize = 10;

pub struct LinesTakenWithoutACheck {
    pub found_by_event: u64,
    number_of_all: usize,
    last: Vec<Event>,
}

impl LinesTakenWithoutACheck {
    pub fn among(events: &[Event]) -> Option<Self> {
        let place_of_the_border = events
            .iter()
            .rposition(|event| UnverifiedJournal::told_by(event).is_some())?;
        let telling: Vec<&Event> = events[..place_of_the_border]
            .iter()
            .filter(|event| tells_of_a_decision_or_a_stop(event))
            .collect();
        let first_shown = telling.len().saturating_sub(LONGEST_SHOWN_PART);
        Some(Self {
            found_by_event: events[place_of_the_border].sequence_number,
            number_of_all: telling.len(),
            last: telling[first_shown..].iter().copied().cloned().collect(),
        })
    }

    pub fn summary(&self, project: &str) -> String {
        let number_of_all = format!(
            "lines about approvals, closed tasks, stops of arteld and settings: {}",
            self.number_of_all
        );
        if self.number_of_all == self.last.len() {
            return number_of_all;
        }
        format!(
            "{number_of_all}, the last {} are shown, \
             all of them are in `artel feed --project {project}`",
            self.last.len()
        )
    }

    pub fn as_written_in_the_day_file(&self) -> Result<Vec<String>, serde_json::Error> {
        self.last.iter().map(serde_json::to_string).collect()
    }
}

fn tells_of_a_decision_or_a_stop(event: &Event) -> bool {
    matches!(
        event.occurrence.kind,
        EventKind::StepApproved
            | EventKind::TaskClosed { .. }
            | EventKind::DaemonStopped
            | EventKind::SettingsChanged { .. }
    )
}
