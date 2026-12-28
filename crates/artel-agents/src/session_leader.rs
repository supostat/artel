use jiff::Timestamp;
use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};

use super::start_time_of_process;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionLeader {
    pub pid: u32,
    pub started_at: Option<Timestamp>,
}

impl SessionLeader {
    pub(crate) fn with_pid(pid: u32) -> Self {
        Self {
            pid,
            started_at: start_time_of_process(pid),
        }
    }

    pub(crate) fn has_lost_its_pid_to_another_process(&self) -> bool {
        !self.is_an_unreaped_child()
            && start_time_of_process(self.pid)
                .is_some_and(|started_at| self.started_at != Some(started_at))
    }

    fn is_an_unreaped_child(&self) -> bool {
        let look_without_reaping =
            WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
        i32::try_from(self.pid)
            .ok()
            .and_then(Pid::from_raw)
            .is_some_and(|pid| waitid(WaitId::Pid(pid), look_without_reaping).is_ok())
    }
}
