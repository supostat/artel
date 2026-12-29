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

    pub fn end_the_survivors(&self) {
        for survivor in self.survivors() {
            survivor.end_when_it_still_runs();
        }
    }

    fn survivors(&self) -> Vec<ProcessOnRecord> {
        let Some(sessions) = SessionsBesideThisProcess::seen_now() else {
            return Vec::new();
        };
        self.processes
            .iter()
            .copied()
            .filter(|process| sessions.have_a_leader_started_at(process.pid, process.started_at))
            .collect()
    }
}
