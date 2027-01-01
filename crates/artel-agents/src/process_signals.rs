use rustix::process::{Pid, Signal, kill_process, kill_process_group};

pub(crate) fn signal_process(process: Pid, signal: Signal) {
    let _the_process_may_have_ended_meanwhile = kill_process(process, signal);
}

pub(crate) fn signal_group(group: Pid, signal: Signal) {
    let _the_group_may_have_ended_meanwhile = kill_process_group(group, signal);
}
