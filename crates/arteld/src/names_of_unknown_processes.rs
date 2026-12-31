use std::collections::BTreeSet;

use artel_agents::LeftProcess;

pub fn names_of_the_unknown(processes: &[LeftProcess]) -> BTreeSet<String> {
    processes
        .iter()
        .map(|LeftProcess { pid, name, .. }| format!("unknown process {pid} ({name})"))
        .collect()
}
