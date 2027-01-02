use rustix::process::{Pid, Signal};

use super::ending_processes::EndingProcesses;
use super::process_family::{ProcessFamily, group_of};
use super::process_signals::{signal_group, signal_process};

pub(crate) struct SuspendedTree {
    leader: Pid,
    members_parents_first: Vec<Pid>,
    groups_parents_first: Vec<Pid>,
}

impl SuspendedTree {
    pub(crate) fn led_by(leader: Pid) -> Self {
        let family = ProcessFamily::led_by(leader);
        let mut groups_parents_first = vec![leader];
        let mut suspended_groups = 0;
        loop {
            let members_parents_first = family.members_parents_first(&groups_parents_first);
            for member in &members_parents_first {
                if let Some(group) = group_of(*member)
                    && !groups_parents_first.contains(&group)
                {
                    groups_parents_first.push(group);
                }
            }
            let groups_still_running = &groups_parents_first[suspended_groups..];
            if groups_still_running.is_empty() {
                return Self {
                    leader,
                    members_parents_first,
                    groups_parents_first,
                };
            }
            for group in groups_still_running {
                signal_group(*group, Signal::STOP);
            }
            suspended_groups = groups_parents_first.len();
        }
    }

    pub(crate) fn kill_all_but_the_leader(&self) {
        for member in self.members_parents_first.iter().rev() {
            if *member != self.leader {
                signal_process(*member, Signal::KILL);
            }
        }
    }

    pub(crate) fn kill(self) {
        for group in self.groups_parents_first.into_iter().rev() {
            signal_group(group, Signal::KILL);
        }
    }

    pub(crate) fn kill_and_wait_for_its_end(self) {
        let ending_processes = EndingProcesses::seen_before_their_end(&self.members_parents_first);
        self.kill();
        ending_processes.wait_until_they_end();
    }
}
