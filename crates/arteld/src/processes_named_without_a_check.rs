use std::collections::BTreeSet;

use artel_agents::SessionsBesideThisProcess;
use artel_proto::Event;

use crate::process_on_record::ProcessOnRecord;

pub struct ProcessesNamedWithoutACheck {
    processes: BTreeSet<ProcessOnRecord>,
}

impl ProcessesNamedWithoutACheck {
    pub fn among(events: &[Event]) -> Self {
        Self {
            processes: events.iter().filter_map(ProcessOnRecord::told_by).collect(),
        }
    }

    pub fn are_none(&self) -> bool {
        self.processes.is_empty()
    }

    pub fn end_the_survivors(&self) {
        let Some(sessions) = SessionsBesideThisProcess::seen_now() else {
            return;
        };
        let survivors: Vec<&ProcessOnRecord> = self
            .processes
            .iter()
            .filter(|process| process.is_a_survivor_among(&sessions))
            .collect();
        for survivor in survivors {
            survivor.end_when_it_still_runs();
        }
    }

    pub fn have_a_survivor_with(&self, pid: u32, sessions: &SessionsBesideThisProcess) -> bool {
        self.processes
            .iter()
            .any(|process| process.pid == pid && process.is_a_survivor_among(sessions))
    }
}
