use std::collections::HashSet;
use std::ffi::OsString;
use std::io;

use rustix::process::{Pid, getpid};

use super::process_responsibility::ProcessResponsibility;
use super::running_processes::FIRST_PROCESS;

pub(crate) fn keep_those_left_to_this_process(
    arguments_of_the_replacement: Option<&[OsString]>,
) -> io::Result<()> {
    let responsibility = ProcessResponsibility::offered_by_the_system()?;
    if responsibility.process_responsible_for(getpid()) == Some(getpid()) {
        return Ok(());
    }
    match arguments_of_the_replacement {
        Some(arguments) => match responsibility.replace_this_program(arguments)? {},
        None => Err(io::Error::other(
            "macOS did not make the keeper responsible for itself",
        )),
    }
}

pub(crate) fn may_have_adopted(
    parent: sysinfo::Pid,
    _only_the_first_process_adopts: &HashSet<sysinfo::Pid>,
) -> bool {
    parent.as_u32() == FIRST_PROCESS
}

pub(crate) fn keeper_of_one_left_behind(process: Pid) -> Option<Pid> {
    ProcessResponsibility::offered_by_the_system()
        .ok()?
        .process_responsible_for(process)
}
