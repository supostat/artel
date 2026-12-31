use artel_core::daemon_record::NICENESS_ADDED_BY_ARTELD;
use rustix::io;
#[cfg(target_os = "linux")]
use rustix::process::{Resource, Rlimit, setrlimit};
use rustix::process::{getpriority_process, setpriority_process};

use crate::daemon_error::DaemonError;

pub struct LoweredPriority {
    pub niceness: i32,
}

impl LoweredPriority {
    pub fn of_this_process_and_everything_it_starts() -> Result<Self, DaemonError> {
        let niceness_at_the_start =
            getpriority_process(None).map_err(DaemonError::priority_not_lowered)?;
        let niceness = niceness_at_the_start.max(0) + NICENESS_ADDED_BY_ARTELD;
        let reached = lowered_for_good_to(niceness).map_err(DaemonError::priority_not_lowered)?;
        if reached != niceness {
            return Err(DaemonError::PriorityAlreadyTooLow {
                niceness_at_the_start,
                reached,
            });
        }
        Ok(Self { niceness })
    }
}

fn lowered_for_good_to(niceness: i32) -> io::Result<i32> {
    #[cfg(target_os = "linux")]
    give_up_the_permission_to_raise_the_priority()?;
    setpriority_process(None, niceness)?;
    getpriority_process(None)
}

#[cfg(target_os = "linux")]
fn give_up_the_permission_to_raise_the_priority() -> io::Result<()> {
    for permission in [Resource::Nice, Resource::Rtprio] {
        setrlimit(
            permission,
            Rlimit {
                current: Some(0),
                maximum: Some(0),
            },
        )?;
    }
    Ok(())
}
