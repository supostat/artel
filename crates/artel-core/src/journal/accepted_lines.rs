use artel_proto::EventKind;

use super::finding::Finding;
use super::inspected_day::InspectedDay;

#[derive(Default)]
pub(super) struct AcceptedLines {
    number: usize,
    ledger_of_the_last_day: Option<String>,
    were_kept_with_a_ledger: bool,
}

impl AcceptedLines {
    pub(super) fn count(&mut self, accepted: &InspectedDay) {
        self.number += accepted.events.len();
        self.ledger_of_the_last_day = Some(accepted.files.name_of_the_ledger());
    }

    pub(super) fn look_for_the_mark_of_a_ledger_in(&mut self, inspected: &InspectedDay) {
        self.were_kept_with_a_ledger |= inspected
            .events
            .iter()
            .any(|written| only_an_arteld_with_a_ledger_writes(&written.event.occurrence.kind));
    }

    pub(super) fn finding_when_the_ledger_is_lost(self) -> Option<Finding> {
        self.ledger_of_the_last_day
            .filter(|_| self.were_kept_with_a_ledger)
            .map(|ledger| Finding::lines_nobody_can_verify(ledger, self.number))
    }
}

fn only_an_arteld_with_a_ledger_writes(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::DaemonStarted { keeps_ledger: true }
            | EventKind::SettingsChanged {
                accepted_files_sha256: Some(_),
                ..
            }
    )
}
