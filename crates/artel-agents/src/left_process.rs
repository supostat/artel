use std::fmt::{self, Display, Formatter};

use jiff::Timestamp;

use super::process_start_time::process_runs_since;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct LeftProcess {
    pub pid: u32,
    pub name: String,
    pub started_at: Timestamp,
}

impl LeftProcess {
    pub fn still_runs(&self) -> bool {
        process_runs_since(self.pid, self.started_at)
    }
}

impl Display for LeftProcess {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let Self {
            pid,
            name,
            started_at,
        } = self;
        write!(formatter, "process {pid} ({name}), started {started_at}")
    }
}
