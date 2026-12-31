use std::collections::HashSet;
use std::ffi::OsStr;

use artel_proto::VARIABLE_WITH_THE_NAME_OF_THE_AGENT;
use jiff::Timestamp;
use rustix::process::getpriority_process;
use sysinfo::{Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System, UpdateKind};

use super::left_descendants::keeper_of_one_left_behind;
use super::process_start_time::start_time_of;
use super::running_processes::{
    is_running, leader_has_ended, process_id, running_processes, session_of,
};

pub(crate) struct ProcessLineage {
    system: System,
    process_and_its_ancestors: Vec<Pid>,
    leaders_and_keepers_nearest_first: Vec<u32>,
    has_outlived_the_leader_of_its_session: bool,
    niceness: i32,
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
        let leaders_and_keepers_nearest_first = leaders_and_keepers_of(&process_and_its_ancestors);
        let has_outlived_the_leader_of_its_session =
            session_of(process).is_some_and(leader_has_ended);
        let niceness = getpriority_process(Some(process_id(process)?)).ok()?;
        is_running(process).then_some(Self {
            system,
            process_and_its_ancestors,
            leaders_and_keepers_nearest_first,
            has_outlived_the_leader_of_its_session,
            niceness,
        })
    }

    pub(crate) fn leaders_and_keepers_nearest_first(&self) -> &[u32] {
        &self.leaders_and_keepers_nearest_first
    }

    pub(crate) fn leaders_and_keepers_nearest_first_to(&self, pid: u32) -> Option<Vec<u32>> {
        let process = Pid::from_u32(pid);
        let leaders_and_keepers =
            leaders_and_keepers_of(&process_and_its_ancestors(&self.system, process)?);
        is_running(process).then_some(leaders_and_keepers)
    }

    pub(crate) fn has_outlived_the_leader_of_its_session(&self) -> bool {
        self.has_outlived_the_leader_of_its_session
    }

    pub(crate) fn niceness(&self) -> i32 {
        self.niceness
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

    pub(crate) fn name_of_the_leader_started_at(
        &self,
        pid: u32,
        started_at: Timestamp,
    ) -> Option<&OsStr> {
        let process = self.system.process(Pid::from_u32(pid))?;
        let is_the_leader = process.status() != ProcessStatus::Zombie
            && start_time_of(process) == Some(started_at)
            && session_of(process.pid()) == Some(pid);
        is_the_leader.then(|| process.name())
    }
}

fn leaders_and_keepers_of(processes: &[Pid]) -> Vec<u32> {
    processes
        .iter()
        .copied()
        .flat_map(|process| [session_of(process), pid_of_the_keeper_of(process)])
        .flatten()
        .collect()
}

fn pid_of_the_keeper_of(process: Pid) -> Option<u32> {
    let keeper = keeper_of_one_left_behind(process_id(process)?)?;
    Some(keeper.as_raw_pid().unsigned_abs())
}

pub(crate) fn ancestors_of(system: &System, process: Pid) -> HashSet<Pid> {
    process_and_its_ancestors(system, process)
        .into_iter()
        .flatten()
        .filter(|ancestor| *ancestor != process)
        .collect()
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
