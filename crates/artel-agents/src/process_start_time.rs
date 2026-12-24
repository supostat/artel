use jiff::Timestamp;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};

pub fn start_time_of_process(pid: u32) -> Option<Timestamp> {
    let pid = sysinfo::Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        false,
        ProcessRefreshKind::nothing(),
    );
    let seconds_since_the_epoch = i64::try_from(system.process(pid)?.start_time()).ok()?;
    Timestamp::from_second(seconds_since_the_epoch).ok()
}
