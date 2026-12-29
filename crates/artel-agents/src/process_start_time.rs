use jiff::Timestamp;
use sysinfo::{Process, ProcessRefreshKind, ProcessesToUpdate, System};

pub fn start_time_of_process(pid: u32) -> Option<Timestamp> {
    let pid = sysinfo::Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        false,
        ProcessRefreshKind::nothing(),
    );
    start_time_of(system.process(pid)?)
}

pub(crate) fn start_time_of(process: &Process) -> Option<Timestamp> {
    let seconds_since_the_epoch = i64::try_from(process.start_time()).ok()?;
    Timestamp::from_second(seconds_since_the_epoch).ok()
}
