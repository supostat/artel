use jiff::Timestamp;
use sysinfo::{Process, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System};

pub fn start_time_of_process(pid: u32) -> Option<Timestamp> {
    let pid = sysinfo::Pid::from_u32(pid);
    start_time_of(system_that_shows_only(pid).process(pid)?)
}

pub fn process_runs_since(pid: u32, started_at: Timestamp) -> bool {
    let pid = sysinfo::Pid::from_u32(pid);
    system_that_shows_only(pid)
        .process(pid)
        .is_some_and(|process| {
            process.status() != ProcessStatus::Zombie && start_time_of(process) == Some(started_at)
        })
}

pub fn start_time_of_the_system() -> Option<Timestamp> {
    moment_of(System::boot_time())
}

pub(crate) fn start_time_of(process: &Process) -> Option<Timestamp> {
    moment_of(process.start_time())
}

fn system_that_shows_only(pid: sysinfo::Pid) -> System {
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        false,
        ProcessRefreshKind::nothing(),
    );
    system
}

fn moment_of(seconds_since_the_epoch: u64) -> Option<Timestamp> {
    Timestamp::from_second(i64::try_from(seconds_since_the_epoch).ok()?).ok()
}
