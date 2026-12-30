use std::collections::BTreeMap;

use artel_agents::{LaunchOwner, SessionsBesideThisProcess};
use artel_core::visible_line::visible_line;
use artel_proto::Event;

use crate::launch_owner_on_record::launch_owner_told_by;
use crate::process_on_record::ProcessOnRecord;
use crate::survivor::Survivor;

pub struct ProcessesNamedWithoutACheck {
    owners: BTreeMap<ProcessOnRecord, Option<LaunchOwner>>,
}

impl ProcessesNamedWithoutACheck {
    pub fn among(events: &[Event]) -> Self {
        let mut owners = BTreeMap::new();
        for event in events {
            if let Some(process) = ProcessOnRecord::told_by(event) {
                owners
                    .entry(process)
                    .or_insert_with(|| launch_owner_told_by(event));
            }
        }
        Self { owners }
    }

    pub fn are_none(&self) -> bool {
        self.owners.is_empty()
    }

    pub fn end_the_survivors(&self) {
        for survivor in self.survivors_seen_now() {
            survivor.process.end_when_it_still_runs();
        }
    }

    pub fn survivors_seen_now(&self) -> Vec<Survivor<'_>> {
        if self.are_none() {
            return Vec::new();
        }
        let Some(sessions) = SessionsBesideThisProcess::seen_now() else {
            return Vec::new();
        };
        self.owners
            .iter()
            .filter_map(|(process, owner)| {
                let name = process.name_when_it_survives_among(&sessions)?;
                Some(Survivor {
                    process,
                    name: visible_line(name.as_encoded_bytes()),
                    owner: owner.as_ref(),
                })
            })
            .collect()
    }

    pub fn have_a_survivor_with(&self, pid: u32, sessions: &SessionsBesideThisProcess) -> bool {
        self.owners.keys().any(|process| {
            process.pid == pid && process.name_when_it_survives_among(sessions).is_some()
        })
    }
}
