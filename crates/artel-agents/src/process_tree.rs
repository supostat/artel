use std::collections::HashSet;

use rustix::process::{Pid, Signal, getpgid, kill_process_group};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

pub fn end_process_tree(leader: Pid) {
    let mut groups_of_the_tree = HashSet::from([leader]);
    let mut suspended_groups = HashSet::new();
    loop {
        groups_of_the_tree.extend(groups_of_descendants(&groups_of_the_tree));
        let groups_still_running: Vec<Pid> = groups_of_the_tree
            .difference(&suspended_groups)
            .copied()
            .collect();
        if groups_still_running.is_empty() {
            break;
        }
        for group in groups_still_running {
            signal_group(group, Signal::STOP);
            suspended_groups.insert(group);
        }
    }
    for group in groups_of_the_tree {
        signal_group(group, Signal::KILL);
    }
}

fn signal_group(group: Pid, signal: Signal) {
    let _the_group_may_have_ended_meanwhile = kill_process_group(group, signal);
}

fn groups_of_descendants(groups: &HashSet<Pid>) -> HashSet<Pid> {
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        false,
        ProcessRefreshKind::nothing(),
    );
    let mut family: HashSet<sysinfo::Pid> = system
        .processes()
        .keys()
        .copied()
        .filter(|process| group_of(*process).is_some_and(|group| groups.contains(&group)))
        .collect();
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
    family.into_iter().filter_map(group_of).collect()
}

fn group_of(process: sysinfo::Pid) -> Option<Pid> {
    let process = i32::try_from(process.as_u32())
        .ok()
        .and_then(Pid::from_raw)?;
    getpgid(Some(process)).ok()
}
