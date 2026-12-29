use artel_proto::{Event, EventKind};

use crate::process_on_record::ProcessOnRecord;

pub struct ProcessesOfTheEarlierDaemon {
    processes: Vec<ProcessOnRecord>,
}

impl ProcessesOfTheEarlierDaemon {
    pub fn recorded_in(events: &[Event]) -> Self {
        let first_event_of_the_earlier_daemon = events
            .iter()
            .rposition(|event| {
                matches!(
                    event.occurrence.kind,
                    EventKind::DaemonStarted { .. } | EventKind::UnverifiedJournalFound { .. }
                )
            })
            .unwrap_or(0);
        Self {
            processes: events[first_event_of_the_earlier_daemon..]
                .iter()
                .filter_map(ProcessOnRecord::told_by)
                .collect(),
        }
    }

    pub fn end_those_that_still_run(&self) {
        for process in &self.processes {
            process.end_when_it_still_runs();
        }
    }
}
