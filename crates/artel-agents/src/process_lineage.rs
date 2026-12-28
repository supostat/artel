use artel_proto::VARIABLE_WITH_THE_NAME_OF_THE_AGENT;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use super::running_processes::{is_running, running_processes, session_of};

pub(crate) struct ProcessLineage {
    system: System,
    process_and_its_ancestors: Vec<Pid>,
    sessions_nearest_first: Vec<u32>,
}

impl ProcessLineage {
    pub(crate) fn of(pid: u32) -> Option<Self> {
        let process = Pid::from_u32(pid);
        let mut system = running_processes();
        let process_and_its_ancestors = process_and_its_ancestors(&system, process)?;
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&process_and_its_ancestors),
            false,
            ProcessRefreshKind::nothing().with_environ(UpdateKind::Always),
        );
        let sessions_nearest_first = process_and_its_ancestors
            .iter()
            .copied()
            .filter_map(session_of)
            .collect();
        is_running(process).then_some(Self {
            system,
            process_and_its_ancestors,
            sessions_nearest_first,
        })
    }

    pub(crate) fn sessions_nearest_first(&self) -> &[u32] {
        &self.sessions_nearest_first
    }

    pub(crate) fn nearest_name_of_an_agent(&self) -> Option<String> {
        self.process_and_its_ancestors
            .iter()
            .filter_map(|process| self.system.process(*process))
            .flat_map(sysinfo::Process::environ)
            .find_map(|variable| {
                variable
                    .to_string_lossy()
                    .strip_prefix(VARIABLE_WITH_THE_NAME_OF_THE_AGENT)?
                    .strip_prefix('=')
                    .map(str::to_owned)
            })
    }

    pub(crate) fn contains(&self, pid: u32) -> bool {
        self.process_and_its_ancestors.contains(&Pid::from_u32(pid))
    }
}

fn process_and_its_ancestors(system: &System, process: Pid) -> Option<Vec<Pid>> {
    let mut lineage = vec![process];
    let mut parent = system.process(process)?.parent();
    while let Some(ancestor) = parent.filter(|ancestor| !lineage.contains(ancestor)) {
        lineage.push(ancestor);
        parent = system.process(ancestor).and_then(sysinfo::Process::parent);
    }
    Some(lineage)
}
