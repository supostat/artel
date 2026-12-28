use nix::unistd::getsid;
use sysinfo::{ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System};

pub(crate) fn running_processes() -> System {
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        false,
        ProcessRefreshKind::nothing().without_tasks(),
    );
    system
}

pub(crate) fn is_running(process: sysinfo::Pid) -> bool {
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[process]),
        false,
        ProcessRefreshKind::nothing(),
    );
    system
        .process(process)
        .is_some_and(|process| process.status() != ProcessStatus::Zombie)
}

pub(crate) fn session_of(process: sysinfo::Pid) -> Option<u32> {
    let process = i32::try_from(process.as_u32()).ok()?;
    let session = getsid(Some(nix::unistd::Pid::from_raw(process))).ok()?;
    let is_visible_from_here = session.as_raw() != 0;
    u32::try_from(session.as_raw())
        .ok()
        .filter(|_| is_visible_from_here)
}
