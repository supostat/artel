use std::ffi::OsString;
use std::io;

use rustix::process::{Pid, getpid};

use super::process_responsibility::ProcessResponsibility;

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

pub(crate) fn is_left_to(process: Pid, keeper: Pid) -> bool {
    ProcessResponsibility::offered_by_the_system()
        .is_ok_and(|responsibility| responsibility.process_responsible_for(process) == Some(keeper))
}
