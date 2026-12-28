use std::collections::{HashMap, HashSet};

use nix::unistd::getpgid;
use rustix::process::Pid;

use super::left_descendants::is_left_to;
use super::running_processes::{running_processes, session_of};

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
                    || is_left_to(**process, self.leader)
            })
            .map(|(process, _)| *process)
            .collect();
        let mut newest_generation: HashSet<Pid> = joined
            .iter()
            .copied()
            .filter(|process| !seen_processes[process].is_a_child_of_any(&joined))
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

fn process_id(process: sysinfo::Pid) -> Option<Pid> {
    i32::try_from(process.as_u32()).ok().and_then(Pid::from_raw)
}
