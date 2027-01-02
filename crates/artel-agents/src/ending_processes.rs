use std::thread;
use std::time::{Duration, Instant};

use jiff::Timestamp;
use rustix::process::Pid;

use super::process_start_time::{process_runs_since, start_time_of_process};

const LONGEST_END_OF_THE_PROCESSES: Duration = Duration::from_secs(3);
const TIME_BETWEEN_LOOKS_AT_THE_PROCESSES: Duration = Duration::from_millis(1);

pub(crate) struct EndingProcesses {
    pids_with_start_times: Vec<(u32, Timestamp)>,
}

impl EndingProcesses {
    pub(crate) fn seen_before_their_end(processes: &[Pid]) -> Self {
        let pids_with_start_times = processes
            .iter()
            .map(|process| process.as_raw_pid().unsigned_abs())
            .filter_map(|pid| Some((pid, start_time_of_process(pid)?)))
            .collect();
        Self {
            pids_with_start_times,
        }
    }

    pub(crate) fn wait_until_they_end(&self) {
        let deadline = Instant::now() + LONGEST_END_OF_THE_PROCESSES;
        while self.somebody_still_runs() && Instant::now() < deadline {
            thread::sleep(TIME_BETWEEN_LOOKS_AT_THE_PROCESSES);
        }
    }

    fn somebody_still_runs(&self) -> bool {
        self.pids_with_start_times
            .iter()
            .any(|(pid, started_at)| process_runs_since(*pid, *started_at))
    }
}
