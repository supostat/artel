use rustix::process::{Pid, Signal, kill_process, kill_process_group};

use super::process_family::{ProcessFamily, group_of};

pub fn end_process_tree(leader: Pid) {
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
    for group in groups_parents_first.into_iter().rev() {
        signal_group(group, Signal::KILL);
    }
}

pub(crate) fn end_the_family_around(leader: Pid) {
    let family = ProcessFamily::led_by(leader);
    let mut suspended_parents_first = Vec::new();
    loop {
        let still_running: Vec<Pid> = family
            .members_parents_first(&[leader])
            .into_iter()
            .filter(|member| *member != leader && !suspended_parents_first.contains(member))
            .collect();
        if still_running.is_empty() {
            break;
        }
        for process in &still_running {
            signal_process(*process, Signal::STOP);
        }
        suspended_parents_first.extend(still_running);
    }
    for process in suspended_parents_first.into_iter().rev() {
        signal_process(process, Signal::KILL);
    }
}

fn signal_group(group: Pid, signal: Signal) {
    let _the_group_may_have_ended_meanwhile = kill_process_group(group, signal);
}

fn signal_process(process: Pid, signal: Signal) {
    let _the_process_may_have_ended_meanwhile = kill_process(process, signal);
}
