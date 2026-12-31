use rustix::process::{Pid, Signal, kill_process_group};

use super::process_family::{ProcessFamily, group_of};

pub(crate) struct SuspendedTree {
    groups_parents_first: Vec<Pid>,
}

impl SuspendedTree {
    pub(crate) fn led_by(leader: Pid) -> Self {
        let family = ProcessFamily::led_by(leader);
        let mut groups_parents_first = vec![leader];
        let mut suspended_groups = 0;
        loop {
            for member in family.members_parents_first(&groups_parents_first) {
                if let Some(group) = group_of(member)
                    && !groups_parents_first.contains(&group)
                {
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
        Self {
            groups_parents_first,
        }
    }

    pub(crate) fn kill(self) {
        for group in self.groups_parents_first.into_iter().rev() {
            signal_group(group, Signal::KILL);
        }
    }
}

fn signal_group(group: Pid, signal: Signal) {
    let _the_group_may_have_ended_meanwhile = kill_process_group(group, signal);
}
