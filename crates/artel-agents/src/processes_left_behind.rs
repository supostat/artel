use std::collections::HashSet;

use rustix::process::{getpriority_process, test_kill_process};
use sysinfo::{Pid, Process, ProcessStatus, System};

use super::LeftProcess;
use super::left_descendants::{keeper_of_one_left_behind, may_have_adopted};
use super::process_lineage::ancestors_of;
use super::process_start_time::start_time_of;
use super::running_processes::{process_id, running_processes, session_of};

pub(crate) struct ProcessesLeftBehind {
    system: System,
    those_above_this_process: HashSet<Pid>,
    sessions_nobody_can_join_from_below: HashSet<u32>,
    niceness_threshold: i32,
}

impl ProcessesLeftBehind {
    pub(crate) fn seen_now(niceness_threshold: i32) -> Self {
        let system = running_processes();
        let this_process = Pid::from_u32(std::process::id());
        let those_above_this_process = ancestors_of(&system, this_process);
        let sessions_nobody_can_join_from_below = those_above_this_process
            .iter()
            .copied()
            .chain([this_process])
            .filter_map(session_of)
            .collect();
        Self {
            system,
            those_above_this_process,
            sessions_nobody_can_join_from_below,
            niceness_threshold,
        }
    }

    pub(crate) fn except_those_under(
        &self,
        is_a_known_launch: impl Fn(u32) -> bool,
    ) -> Vec<LeftProcess> {
        let mut left: Vec<LeftProcess> = self
            .system
            .processes()
            .values()
            .filter(|process| self.has_lost_its_parent(process))
            .filter(|process| self.was_started_by_an_arteld(process.pid()))
            .filter(|process| !is_under(process.pid(), &is_a_known_launch))
            .filter_map(described)
            .collect();
        left.sort();
        left
    }

    fn has_lost_its_parent(&self, process: &Process) -> bool {
        process.status() != ProcessStatus::Zombie
            && process
                .parent()
                .is_some_and(|parent| may_have_adopted(parent, &self.those_above_this_process))
    }

    fn was_started_by_an_arteld(&self, process: Pid) -> bool {
        let leads_or_follows_a_launched_leader = session_of(process).is_some_and(|session| {
            !self.sessions_nobody_can_join_from_below.contains(&session)
                && !self.runs_with_the_usual_priority(Pid::from_u32(session))
        });
        leads_or_follows_a_launched_leader
            && self.runs_with_the_lowered_priority(process)
            && process_id(process).is_some_and(|process| test_kill_process(process).is_ok())
    }

    fn runs_with_the_lowered_priority(&self, process: Pid) -> bool {
        niceness_of(process).is_some_and(|niceness| niceness >= self.niceness_threshold)
    }

    fn runs_with_the_usual_priority(&self, process: Pid) -> bool {
        niceness_of(process).is_some_and(|niceness| niceness < self.niceness_threshold)
    }
}

fn is_under(process: Pid, is_a_known_launch: impl Fn(u32) -> bool) -> bool {
    let keeper = process_id(process).and_then(keeper_of_one_left_behind);
    session_of(process)
        .into_iter()
        .chain(keeper.map(|keeper| keeper.as_raw_pid().unsigned_abs()))
        .any(is_a_known_launch)
}

fn niceness_of(process: Pid) -> Option<i32> {
    getpriority_process(Some(process_id(process)?)).ok()
}

fn described(process: &Process) -> Option<LeftProcess> {
    Some(LeftProcess {
        pid: process.pid().as_u32(),
        name: process.name().to_string_lossy().into_owned(),
        started_at: start_time_of(process)?,
    })
}
