use std::ffi::OsStr;

use artel_agents::{
    SessionsBesideThisProcess, end_process_tree_and_wait_for_its_end,
    end_the_tree_and_tell_whether_its_leader_was_there, process_runs_since, start_time_of_process,
};
use artel_proto::{Event, EventKind};
use jiff::Timestamp;
use rustix::process::Pid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProcessOnRecord {
    pub pid: u32,
    pub started_at: Timestamp,
}

impl ProcessOnRecord {
    pub fn told_by(event: &Event) -> Option<Self> {
        match event.occurrence.kind {
            EventKind::AgentStarted { pid, started_at }
            | EventKind::GateStarted {
                pid,
                started_at: Some(started_at),
                ..
            }
            | EventKind::CheckCommandStarted {
                pid,
                started_at: Some(started_at),
                ..
            }
            | EventKind::BranchSyncStarted {
                pid,
                started_at: Some(started_at),
                ..
            } => Some(Self { pid, started_at }),
            _ => None,
        }
    }

    pub fn name_when_it_survives_among<'sessions>(
        &self,
        sessions: &'sessions SessionsBesideThisProcess,
    ) -> Option<&'sessions OsStr> {
        sessions.name_of_the_leader_started_at(self.pid, self.started_at)
    }

    pub fn end_when_it_still_runs(&self) {
        if start_time_of_process(self.pid) != Some(self.started_at) {
            return;
        }
        if let Some(leader) = self.leader() {
            end_process_tree_and_wait_for_its_end(leader);
        }
    }

    pub fn ends_with_its_whole_tree(&self) -> bool {
        process_runs_since(self.pid, self.started_at)
            && self.leader().is_some_and(|leader| {
                end_the_tree_and_tell_whether_its_leader_was_there(leader, self.started_at)
            })
    }

    fn leader(&self) -> Option<Pid> {
        i32::try_from(self.pid).ok().and_then(Pid::from_raw)
    }
}
