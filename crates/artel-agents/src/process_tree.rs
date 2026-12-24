use std::collections::HashSet;

use rustix::process::{Pid, Signal, getpgid, kill_process_group};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

pub fn end_process_tree(leader: Pid) {
    let mut suspended_groups = HashSet::from([leader]);
    signal_group(leader, Signal::STOP);
    loop {
        let groups_still_running: Vec<Pid> = groups_of_descendants(leader)
            .into_iter()
            .filter(|group| !suspended_groups.contains(group))
            .collect();
        if groups_still_running.is_empty() {
            break;
        }
        for group in groups_still_running {
            signal_group(group, Signal::STOP);
            suspended_groups.insert(group);
        }
    }
    for group in suspended_groups {
        signal_group(group, Signal::KILL);
    }
}

fn signal_group(group: Pid, signal: Signal) {
    let _the_group_may_have_ended_meanwhile = kill_process_group(group, signal);
}

fn groups_of_descendants(leader: Pid) -> HashSet<Pid> {
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        false,
        ProcessRefreshKind::nothing(),
    );
    let leader = sysinfo::Pid::from_u32(leader.as_raw_nonzero().get().unsigned_abs());
    let mut family = HashSet::from([leader]);
    let mut newest_generation = family.clone();
    while !newest_generation.is_empty() {
        newest_generation = system
            .processes()
            .values()
            .filter(|process| {
                process
                    .parent()
                    .is_some_and(|parent| newest_generation.contains(&parent))
            })
            .map(sysinfo::Process::pid)
            .filter(|child| !family.contains(child))
            .collect();
        family.extend(&newest_generation);
    }
    family
        .into_iter()
        .filter(|member| *member != leader)
        .filter_map(group_of)
        .collect()
}

fn group_of(process: sysinfo::Pid) -> Option<Pid> {
    let process = i32::try_from(process.as_u32())
        .ok()
        .and_then(Pid::from_raw)?;
    getpgid(Some(process)).ok()
}
