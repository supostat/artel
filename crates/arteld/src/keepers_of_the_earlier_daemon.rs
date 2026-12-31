use std::collections::BTreeSet;

use artel_agents::{LaunchOwner, end_those_left_in_the_session, start_time_of_the_system};
use artel_core::daemon_record::{DaemonRecordError, KeeperNote, KeeperNotes};

use crate::process_on_record::ProcessOnRecord;

pub struct KeepersOfTheEarlierDaemon {
    pub agents: BTreeSet<String>,
    pub lost: Vec<KeeperNote>,
    pub ended: Vec<KeeperNote>,
}

impl KeepersOfTheEarlierDaemon {
    pub fn ended_by_their_notes(
        notes: &KeeperNotes,
        niceness_threshold: i32,
    ) -> Result<Self, DaemonRecordError> {
        let left_notes = notes.read()?;
        let agents = left_notes.iter().map(name_of_the_agent).collect();
        let mut lost = Vec::new();
        let mut ended = Vec::new();
        for note in left_notes {
            let keeper = ProcessOnRecord {
                pid: note.pid,
                started_at: note.started_at,
            };
            let has_left_nobody =
                keeper.ends_with_its_whole_tree() || was_written_before_the_system_started(&note);
            if has_left_nobody {
                ended.push(note);
            } else if notes.hold(&note) {
                end_those_left_in_the_session(keeper.pid, keeper.started_at, niceness_threshold);
                lost.push(note);
            }
        }
        Ok(Self {
            agents,
            lost,
            ended,
        })
    }
}

fn name_of_the_agent(note: &KeeperNote) -> String {
    LaunchOwner::AgentOfTheTask {
        task: note.task.clone(),
        agent: note.agent.clone(),
    }
    .to_string()
}

fn was_written_before_the_system_started(note: &KeeperNote) -> bool {
    start_time_of_the_system().is_some_and(|started_at| note.started_at < started_at)
}
