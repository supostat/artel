use std::ffi::OsStr;

use jiff::Timestamp;

use super::process_lineage::ProcessLineage;

pub struct SessionsBesideThisProcess {
    lineage_of_this_process: ProcessLineage,
}

impl SessionsBesideThisProcess {
    pub fn seen_now() -> Option<Self> {
        Some(Self {
            lineage_of_this_process: ProcessLineage::of(std::process::id())?,
        })
    }

    pub fn name_of_the_leader_started_at(&self, pid: u32, started_at: Timestamp) -> Option<&OsStr> {
        let lineage = &self.lineage_of_this_process;
        let its_end_would_end_this_process =
            lineage.leaders_and_keepers_nearest_first().contains(&pid);
        if its_end_would_end_this_process {
            return None;
        }
        lineage.name_of_the_leader_started_at(pid, started_at)
    }

    pub fn leaders_nearest_first_to(&self, pid: u32) -> Option<Vec<u32>> {
        self.lineage_of_this_process
            .leaders_and_keepers_nearest_first_to(pid)
    }
}
