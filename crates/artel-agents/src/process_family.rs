use std::collections::{HashMap, HashSet};

use nix::unistd::getpgid;
use rustix::process::Pid;

use super::left_descendants::keeper_of_one_left_behind;
use super::running_processes::{process_id, running_processes, session_of};

pub(crate) struct ProcessFamily {
    leader: Pid,
}

struct SeenProcess {
    parent: Option<Pid>,
    session: Option<u32>,
}

impl ProcessFamily {
    pub(crate) fn led_by(leader: Pid) -> Self {
        Self { leader }
    }

    pub(crate) fn members_parents_first(&self, groups_of_the_family: &[Pid]) -> Vec<Pid> {
        let seen_processes = seen_processes();
        let joined: HashSet<Pid> = seen_processes
            .iter()
            .filter(|(process, seen)| {
                group_of(**process).is_some_and(|group| groups_of_the_family.contains(&group))
                    || self.leads_the_session_of(seen)
                    || keeper_of_one_left_behind(**process) == Some(self.leader)
            })
            .map(|(process, _)| *process)
            .collect();
        with_their_descendants_parents_first(&joined, &seen_processes)
    }

    fn leads_the_session_of(&self, process: &SeenProcess) -> bool {
        process.session == Some(self.leader.as_raw_pid().unsigned_abs())
    }
}

impl SeenProcess {
    fn is_a_child_of_any(&self, processes: &HashSet<Pid>) -> bool {
        self.parent
            .is_some_and(|parent| processes.contains(&parent))
    }
}

pub(crate) fn those_seen_with_their_descendants_parents_first(processes: &[Pid]) -> Vec<Pid> {
    let seen_processes = seen_processes();
    let seen = processes
        .iter()
        .copied()
        .filter(|process| seen_processes.contains_key(process))
        .collect();
    with_their_descendants_parents_first(&seen, &seen_processes)
}

fn with_their_descendants_parents_first(
    processes: &HashSet<Pid>,
    seen_processes: &HashMap<Pid, SeenProcess>,
) -> Vec<Pid> {
    let mut newest_generation: HashSet<Pid> = processes
        .iter()
        .copied()
        .filter(|process| !seen_processes[process].is_a_child_of_any(processes))
        .collect();
    let mut members: HashSet<Pid> = HashSet::new();
    let mut parents_first = Vec::new();
    while !newest_generation.is_empty() {
        members.extend(&newest_generation);
        parents_first.extend(&newest_generation);
        newest_generation = seen_processes
            .iter()
            .filter(|(process, seen)| {
                seen.is_a_child_of_any(&newest_generation) && !members.contains(*process)
            })
            .map(|(process, _)| *process)
            .collect();
    }
    parents_first
}

pub(crate) fn group_of(process: Pid) -> Option<Pid> {
    let group = getpgid(Some(nix::unistd::Pid::from_raw(process.as_raw_pid()))).ok()?;
    Pid::from_raw(group.as_raw())
}

fn seen_processes() -> HashMap<Pid, SeenProcess> {
    running_processes()
        .processes()
        .values()
        .filter_map(|process| {
            Some((
                process_id(process.pid())?,
                SeenProcess {
                    parent: process.parent().and_then(process_id),
                    session: session_of(process.pid()),
                },
            ))
        })
        .collect()
}
