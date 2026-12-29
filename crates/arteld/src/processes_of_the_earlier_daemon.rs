use artel_agents::{end_process_tree, start_time_of_process};
use artel_proto::{Event, EventKind};
use jiff::Timestamp;
use rustix::process::Pid;

pub struct ProcessesOfTheEarlierDaemon {
    pids_with_start_times: Vec<(u32, Timestamp)>,
}

impl ProcessesOfTheEarlierDaemon {
    pub fn recorded_in(events: &[Event]) -> Self {
        let first_event_of_the_earlier_daemon = events
            .iter()
            .rposition(|event| matches!(event.occurrence.kind, EventKind::DaemonStarted { .. }))
            .unwrap_or(0);
        Self {
            pids_with_start_times: events[first_event_of_the_earlier_daemon..]
                .iter()
                .filter_map(|event| match event.occurrence.kind {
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
                    } => Some((pid, started_at)),
                    _ => None,
                })
                .collect(),
        }
    }

    pub fn end_those_that_still_run(&self) {
        for (pid, started_at) in &self.pids_with_start_times {
            if start_time_of_process(*pid) == Some(*started_at)
                && let Some(leader) = i32::try_from(*pid).ok().and_then(Pid::from_raw)
            {
                end_process_tree(leader);
            }
        }
    }
}
