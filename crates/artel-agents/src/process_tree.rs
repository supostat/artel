use std::collections::HashSet;

use nix::unistd::getpgid;
use rustix::process::{Pid, Signal, kill_process_group};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

pub fn end_process_tree(leader: Pid) {
    let mut groups_parents_first = vec![leader];
    let mut suspended_groups = 0;
    loop {
        for group in groups_with_their_descendants(&groups_parents_first) {
            if !groups_parents_first.contains(&group) {
                groups_parents_first.push(group);
            }
        }
        let groups_still_running = &groups_parents_first[suspended_groups..];
        if groups_still_running.is_empty() {
            break;
        }
        for group in groups_still_running {
            signal_group(*group, Signal::STOP);
        }
        suspended_groups = groups_parents_first.len();
    }
    for group in groups_parents_first.into_iter().rev() {
        signal_group(group, Signal::KILL);
    }
}

fn signal_group(group: Pid, signal: Signal) {
    let _the_group_may_have_ended_meanwhile = kill_process_group(group, signal);
}

fn groups_with_their_descendants(groups: &[Pid]) -> Vec<Pid> {
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        false,
        ProcessRefreshKind::nothing(),
    );
    let mut newest_generation: Vec<sysinfo::Pid> = system
        .processes()
        .keys()
        .copied()
        .filter(|process| group_of(*process).is_some_and(|group| groups.contains(&group)))
        .collect();
    let mut family: HashSet<sysinfo::Pid> = newest_generation.iter().copied().collect();
    let mut groups_parents_first = Vec::new();
    while !newest_generation.is_empty() {
        groups_parents_first.extend(newest_generation.iter().copied().filter_map(group_of));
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
    groups_parents_first
}

fn group_of(process: sysinfo::Pid) -> Option<Pid> {
    let process = i32::try_from(process.as_u32())
        .ok()
        .and_then(Pid::from_raw)?;
    let group = getpgid(Some(nix::unistd::Pid::from_raw(process.as_raw_pid()))).ok()?;
    Pid::from_raw(group.as_raw())
}
