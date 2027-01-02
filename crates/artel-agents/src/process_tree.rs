use jiff::Timestamp;
use rustix::process::{Pid, Signal, getpriority_process};

use super::LeftProcess;
use super::ending_processes::EndingProcesses;
use super::process_family::{ProcessFamily, those_seen_with_their_descendants_parents_first};
use super::process_signals::signal_process;
use super::process_start_time::{process_runs_since, start_time_of_process};
use super::running_processes::{process_id, running_processes, session_of};
use super::suspended_tree::SuspendedTree;

pub fn end_process_tree(leader: Pid) {
    SuspendedTree::led_by(leader).kill();
}

pub fn end_process_tree_and_wait_for_its_end(leader: Pid) {
    SuspendedTree::led_by(leader).kill_and_wait_for_its_end();
}

pub fn end_the_tree_and_tell_whether_its_leader_was_there(
    leader: Pid,
    leader_started_at: Timestamp,
) -> bool {
    let tree = SuspendedTree::led_by(leader);
    let leader_was_there =
        process_runs_since(leader.as_raw_pid().unsigned_abs(), leader_started_at);
    tree.kill_and_wait_for_its_end();
    leader_was_there
}

pub(crate) fn end_the_family_around(leader: Pid) {
    let family = ProcessFamily::led_by(leader);
    end_everyone_in(|| {
        family
            .members_parents_first(&[leader])
            .into_iter()
            .filter(|member| *member != leader)
            .collect()
    });
}

pub fn end_those_left_in_the_session(
    leader: u32,
    leader_started_at: Timestamp,
    niceness_threshold: i32,
) {
    let pid_leads_another_session =
        start_time_of_process(leader).is_some_and(|started_at| started_at != leader_started_at);
    if pid_leads_another_session {
        return;
    }
    let suspended_parents_first = everyone_suspended_in(|| {
        running_processes()
            .processes()
            .keys()
            .filter(|process| session_of(**process) == Some(leader))
            .filter_map(|process| process_id(*process))
            .filter(|process| {
                getpriority_process(Some(*process))
                    .is_ok_and(|niceness| niceness >= niceness_threshold)
            })
            .collect()
    });
    let ending_processes = EndingProcesses::seen_before_their_end(&suspended_parents_first);
    kill_children_first(&suspended_parents_first);
    ending_processes.wait_until_they_end();
}

pub fn end_the_processes_with_their_descendants(processes: &[LeftProcess]) -> Vec<u32> {
    let ended = end_everyone_in(|| {
        let those_that_still_run: Vec<Pid> = processes
            .iter()
            .filter(|process| process.still_runs())
            .filter_map(|process| process_id(sysinfo::Pid::from_u32(process.pid)))
            .collect();
        those_seen_with_their_descendants_parents_first(&those_that_still_run)
    });
    ended
        .into_iter()
        .map(|process| process.as_raw_pid().unsigned_abs())
        .collect()
}

fn end_everyone_in(family: impl Fn() -> Vec<Pid>) -> Vec<Pid> {
    let suspended_parents_first = everyone_suspended_in(family);
    kill_children_first(&suspended_parents_first);
    suspended_parents_first
}

fn everyone_suspended_in(family: impl Fn() -> Vec<Pid>) -> Vec<Pid> {
    let mut suspended_parents_first = Vec::new();
    loop {
        let still_running: Vec<Pid> = family()
            .into_iter()
            .filter(|member| !suspended_parents_first.contains(member))
            .collect();
        if still_running.is_empty() {
            return suspended_parents_first;
        }
        for process in &still_running {
            signal_process(*process, Signal::STOP);
        }
        suspended_parents_first.extend(still_running);
    }
}

fn kill_children_first(suspended_parents_first: &[Pid]) {
    for process in suspended_parents_first.iter().rev() {
        signal_process(*process, Signal::KILL);
    }
}
